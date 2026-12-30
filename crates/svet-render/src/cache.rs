//! Device-scoped `wgpu::PipelineCache` backed by a checksummed byte envelope (ADR-0150).
//!
//! `svet-render` performs no filesystem I/O: [`ShaderCache::open`] validates optional initial
//! bytes against a 36-byte little-endian `SVETPC01` envelope (magic, format version,
//! deterministic FNV-1a 64 engine+adapter+driver+WGSL key hash, payload length and payload
//! FNV-1a 64 checksum) before handing the driver payload to `wgpu` with `fallback: true`, and
//! registers the cache for the lifetime of the [`ShaderCache`] handle on its [`wgpu::Device`].
//! Consumers call [`ShaderCache::bytes`] to retrieve fresh envelope bytes for persistence.

/// Why [`ShaderCache::open`] started with an empty driver pipeline cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColdReason {
    /// The adapter or device does not expose `wgpu::Features::PIPELINE_CACHE` or has no cache key.
    Unsupported,
    /// No initial cache bytes were supplied.
    NoBytes,
    /// The supplied bytes failed the `SVETPC01` header, length or payload FNV-1a 64 checksum check.
    Envelope,
    /// The envelope was intact, but its adapter/driver/engine/WGSL key differed from this build.
    Key,
}

/// Whether [`ShaderCache::open`] loaded validated initial bytes or started cold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheStatus {
    /// Validated initial bytes matched this adapter, driver and WGSL sources.
    Warm,
    /// Started with an empty cache for the given [`ColdReason`].
    Cold(ColdReason),
}

const MAGIC: &[u8; 8] = b"SVETPC01";
const VERSION: u32 = 1;
const HEADER_BYTES: usize = 36;
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

struct Fnv1a64(u64);

impl Fnv1a64 {
    fn new() -> Self {
        Self(FNV_OFFSET)
    }

    fn write(&mut self, bytes: &[u8]) {
        let mut h = self.0;
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(FNV_PRIME);
        }
        self.0 = h;
    }

    fn write_slice(&mut self, bytes: &[u8]) {
        self.write(&(bytes.len() as u64).to_le_bytes());
        self.write(bytes);
    }

    fn finish(self) -> u64 {
        self.0
    }
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h = Fnv1a64::new();
    h.write(bytes);
    h.finish()
}

fn backend_tag(backend: wgpu::Backend) -> u8 {
    match backend {
        wgpu::Backend::Noop => 0,
        wgpu::Backend::Vulkan => 1,
        wgpu::Backend::Metal => 2,
        wgpu::Backend::Dx12 => 3,
        wgpu::Backend::Gl => 4,
        wgpu::Backend::BrowserWebGpu => 5,
    }
}

fn all_shader_sources(shader_f16: bool) -> Vec<(&'static str, &'static str, String)> {
    let mut out: Vec<(&'static str, &'static str, String)> =
        crate::frame::shader_sources_for(shader_f16)
            .into_iter()
            .map(|s| (s.label, s.entry, s.source))
            .collect();
    out.push(("hud", "fs_main", crate::hud::HUD_WGSL.to_owned()));
    out.push((
        "present",
        "fs_main",
        crate::present::PRESENT_WGSL.to_owned(),
    ));
    out.push((
        "loading",
        "fs_main",
        crate::loading::LOADING_WGSL.to_owned(),
    ));
    out.push(("bloom", "bloom_wgsl", crate::frame::BLOOM_WGSL.to_owned()));
    out
}

#[derive(Clone, Copy)]
struct AdapterIdentity<'a> {
    vendor: u32,
    device: u32,
    backend: wgpu::Backend,
    driver: &'a str,
    driver_info: &'a str,
}

impl<'a> AdapterIdentity<'a> {
    fn of(info: &'a wgpu::AdapterInfo) -> Self {
        Self {
            vendor: info.vendor,
            device: info.device,
            backend: info.backend,
            driver: &info.driver,
            driver_info: &info.driver_info,
        }
    }
}

fn key_hash_from_parts(
    wgpu_key: &str,
    id: AdapterIdentity<'_>,
    crate_version: &str,
    shader_f16: bool,
    shaders: &[(&str, &str, &str)],
) -> u64 {
    let mut h = Fnv1a64::new();
    h.write_slice(MAGIC);
    h.write(&VERSION.to_le_bytes());
    h.write_slice(wgpu_key.as_bytes());
    h.write(&id.vendor.to_le_bytes());
    h.write(&id.device.to_le_bytes());
    h.write(&[backend_tag(id.backend), u8::from(shader_f16)]);
    h.write_slice(id.driver.as_bytes());
    h.write_slice(id.driver_info.as_bytes());
    h.write_slice(crate_version.as_bytes());
    h.write(&(shaders.len() as u64).to_le_bytes());
    for &(label, entry, source) in shaders {
        h.write_slice(label.as_bytes());
        h.write_slice(entry.as_bytes());
        h.write_slice(source.as_bytes());
    }
    h.finish()
}

fn format_file_key(wgpu_key: &str, hash: u64) -> String {
    format!("{wgpu_key}-{hash:016x}")
}

#[cfg(test)]
fn file_key_from_parts(
    wgpu_key: &str,
    id: AdapterIdentity<'_>,
    crate_version: &str,
    shader_f16: bool,
    shaders: &[(&str, &str, &str)],
) -> String {
    format_file_key(
        wgpu_key,
        key_hash_from_parts(wgpu_key, id, crate_version, shader_f16, shaders),
    )
}

fn adapter_key_hash(wgpu_key: &str, info: &wgpu::AdapterInfo, shader_f16: bool) -> u64 {
    let owned = all_shader_sources(shader_f16);
    let refs: Vec<(&str, &str, &str)> =
        owned.iter().map(|(l, e, s)| (*l, *e, s.as_str())).collect();
    key_hash_from_parts(
        wgpu_key,
        AdapterIdentity::of(info),
        env!("CARGO_PKG_VERSION"),
        shader_f16,
        &refs,
    )
}

fn encode_envelope(key_hash: u64, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_BYTES + payload.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&key_hash.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    out.extend_from_slice(&fnv1a64(payload).to_le_bytes());
    out.extend_from_slice(payload);
    out
}

fn decode_envelope(bytes: &[u8], expected_key_hash: u64) -> Result<&[u8], ColdReason> {
    if bytes.len() < HEADER_BYTES {
        return Err(ColdReason::Envelope);
    }
    if &bytes[0..8] != MAGIC {
        return Err(ColdReason::Envelope);
    }
    let version = u32::from_le_bytes(bytes[8..12].try_into().expect("4 bytes"));
    if version != VERSION {
        return Err(ColdReason::Envelope);
    }
    let key_hash = u64::from_le_bytes(bytes[12..20].try_into().expect("8 bytes"));
    let payload_len = u64::from_le_bytes(bytes[20..28].try_into().expect("8 bytes"));
    let payload_checksum = u64::from_le_bytes(bytes[28..36].try_into().expect("8 bytes"));
    let payload = &bytes[HEADER_BYTES..];
    if payload_len == 0 || payload.len() as u64 != payload_len {
        return Err(ColdReason::Envelope);
    }
    if fnv1a64(payload) != payload_checksum {
        return Err(ColdReason::Envelope);
    }
    if key_hash != expected_key_hash {
        return Err(ColdReason::Key);
    }
    Ok(payload)
}

/// Device-scoped `wgpu::PipelineCache` registration for `svet-render` (ADR-0150).
///
/// While alive, every compute and render pipeline created by `svet-render` on its
/// [`wgpu::Device`] consults this cache automatically. Dropping the handle detaches its entry
/// from the device registry without affecting any other device.
pub struct ShaderCache {
    device: wgpu::Device,
    inner: Option<wgpu::PipelineCache>,
    token: u64,
    key_hash: u64,
    status: CacheStatus,
}

impl ShaderCache {
    /// Optional `wgpu::Features` to include in `DeviceDescriptor::required_features` so this
    /// adapter can back [`ShaderCache`].
    pub fn wanted_features(adapter: &wgpu::Adapter) -> wgpu::Features {
        adapter.features() & wgpu::Features::PIPELINE_CACHE
    }

    /// Deterministic filename stem identifying this adapter, driver, crate version,
    /// `SHADER_F16` capability (ADR-0088) and WGSL sources, or `None` when `adapter` does not
    /// support `PIPELINE_CACHE` or has no cache key.
    pub fn file_key(adapter: &wgpu::Adapter) -> Option<String> {
        if !adapter.features().contains(wgpu::Features::PIPELINE_CACHE) {
            return None;
        }
        let info = adapter.get_info();
        let wgpu_key = wgpu::util::pipeline_cache_key(&info)?;
        let hash = adapter_key_hash(
            &wgpu_key,
            &info,
            adapter.features().contains(wgpu::Features::SHADER_F16),
        );
        Some(format_file_key(&wgpu_key, hash))
    }

    /// Opens a pipeline cache on `device` for `adapter`, validating optional `initial_bytes`
    /// produced by a previous [`ShaderCache::bytes`] call (including `device`'s `SHADER_F16`
    /// feature state so `f32` and `f16` devices never share blobs, ADR-0088), and attaches it
    /// to `device`'s pipeline builders until this [`ShaderCache`] is dropped.
    pub fn open(
        adapter: &wgpu::Adapter,
        device: &wgpu::Device,
        initial_bytes: Option<&[u8]>,
    ) -> Self {
        let info = adapter.get_info();
        let supported = adapter.features().contains(wgpu::Features::PIPELINE_CACHE)
            && device.features().contains(wgpu::Features::PIPELINE_CACHE);
        let Some(wgpu_key) = supported
            .then(|| wgpu::util::pipeline_cache_key(&info))
            .flatten()
        else {
            return Self {
                device: device.clone(),
                inner: None,
                token: 0,
                key_hash: 0,
                status: CacheStatus::Cold(ColdReason::Unsupported),
            };
        };
        let key_hash = adapter_key_hash(
            &wgpu_key,
            &info,
            device.features().contains(wgpu::Features::SHADER_F16),
        );
        let (payload, status) = match initial_bytes {
            None => (None, CacheStatus::Cold(ColdReason::NoBytes)),
            Some(bytes) => match decode_envelope(bytes, key_hash) {
                Ok(payload) => (Some(payload), CacheStatus::Warm),
                Err(reason) => (None, CacheStatus::Cold(reason)),
            },
        };
        // SAFETY: `payload` passed the 36-byte `SVETPC01` magic, format version, FNV-1a 64
        // payload checksum and deterministic adapter+driver+crate+WGSL key check for this
        // adapter; `fallback: true` guarantees `wgpu` falls back to an empty cache if the
        // driver still declines the blob.
        let cache = unsafe {
            device.create_pipeline_cache(&wgpu::PipelineCacheDescriptor {
                label: Some("svet shader cache"),
                data: payload,
                fallback: true,
            })
        };
        let token = crate::gpu_util::register_pipeline_cache(device, cache.clone());
        Self {
            device: device.clone(),
            inner: Some(cache),
            token,
            key_hash,
            status,
        }
    }

    /// Whether this cache started warm from validated initial bytes or cold.
    pub fn status(&self) -> CacheStatus {
        self.status
    }

    /// Current driver pipeline cache bytes wrapped in the checksummed 36-byte `SVETPC01`
    /// envelope, or `None` when unsupported or empty.
    pub fn bytes(&self) -> Option<Vec<u8>> {
        let payload = self.inner.as_ref()?.get_data()?;
        if payload.is_empty() {
            return None;
        }
        Some(encode_envelope(self.key_hash, &payload))
    }
}

impl Drop for ShaderCache {
    fn drop(&mut self) {
        if self.token != 0 {
            crate::gpu_util::clear_pipeline_cache_token(&self.device, self.token);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_id() -> AdapterIdentity<'static> {
        AdapterIdentity {
            vendor: 0x10de,
            device: 0x24dd,
            backend: wgpu::Backend::Vulkan,
            driver: "NVIDIA",
            driver_info: "570.124.04",
        }
    }

    #[test]
    fn fnv1a64_matches_standard_test_vectors() {
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(b"foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn file_key_is_deterministic_and_flips_on_shader_or_driver_byte_change() {
        let id = sample_id();
        let owned = all_shader_sources(false);
        assert!(
            owned
                .iter()
                .any(|(l, _, s)| *l == "hud" && s == crate::hud::HUD_WGSL)
        );
        assert!(
            owned
                .iter()
                .any(|(l, _, s)| *l == "present" && s == crate::present::PRESENT_WGSL)
        );
        assert!(
            owned
                .iter()
                .any(|(l, _, s)| *l == "loading" && s == crate::loading::LOADING_WGSL)
        );
        assert!(
            owned
                .iter()
                .any(|(l, _, s)| *l == "bloom" && s == crate::frame::BLOOM_WGSL)
        );
        let refs: Vec<(&str, &str, &str)> =
            owned.iter().map(|(l, e, s)| (*l, *e, s.as_str())).collect();

        let base = file_key_from_parts("wgpu_vulkan_test", id, "0.1.0", false, &refs);
        let again = file_key_from_parts("wgpu_vulkan_test", id, "0.1.0", false, &refs);
        assert_eq!(base, again, "file_key must be deterministic (FNV-1a 64)");

        // Enabling `SHADER_F16` (ADR-0088) flips the key so f32 and f16 blobs never collide.
        let owned_f16 = all_shader_sources(true);
        let refs_f16: Vec<(&str, &str, &str)> = owned_f16
            .iter()
            .map(|(l, e, s)| (*l, *e, s.as_str()))
            .collect();
        assert_ne!(
            file_key_from_parts("wgpu_vulkan_test", id, "0.1.0", true, &refs_f16),
            base,
            "SHADER_F16 must flip file_key"
        );
        assert_ne!(
            file_key_from_parts("wgpu_vulkan_test", id, "0.1.0", true, &refs),
            base,
            "shader_f16 feature bit alone must flip file_key"
        );

        // 1-byte change in a WGSL source flips the key.
        let mut flipped_shader = owned.clone();
        flipped_shader[0].2.push(' ');
        let flipped_refs: Vec<(&str, &str, &str)> = flipped_shader
            .iter()
            .map(|(l, e, s)| (*l, *e, s.as_str()))
            .collect();
        assert_ne!(
            file_key_from_parts("wgpu_vulkan_test", id, "0.1.0", false, &flipped_refs),
            base
        );

        // 1-byte change in HUD / PRESENT / LOADING / BLOOM WGSL flips the key.
        for label in ["hud", "present", "loading", "bloom"] {
            let mut mutated = owned.clone();
            let entry = mutated
                .iter_mut()
                .find(|(l, _, _)| *l == label)
                .unwrap_or_else(|| panic!("missing {label}"));
            entry.2.push(' ');
            let mutated_refs: Vec<(&str, &str, &str)> = mutated
                .iter()
                .map(|(l, e, s)| (*l, *e, s.as_str()))
                .collect();
            assert_ne!(
                file_key_from_parts("wgpu_vulkan_test", id, "0.1.0", false, &mutated_refs),
                base,
                "{label} change must flip file_key"
            );
        }

        // 1-byte change in driver or driver_info flips the key.
        let driver_changed = AdapterIdentity {
            driver: "NVIDIA2",
            ..id
        };
        assert_ne!(
            file_key_from_parts("wgpu_vulkan_test", driver_changed, "0.1.0", false, &refs),
            base
        );
        let info_changed = AdapterIdentity {
            driver_info: "570.124.05",
            ..id
        };
        assert_ne!(
            file_key_from_parts("wgpu_vulkan_test", info_changed, "0.1.0", false, &refs),
            base
        );
        let vendor_changed = AdapterIdentity {
            vendor: id.vendor ^ 1,
            ..id
        };
        assert_ne!(
            file_key_from_parts("wgpu_vulkan_test", vendor_changed, "0.1.0", false, &refs),
            base
        );
        let device_changed = AdapterIdentity {
            device: id.device ^ 1,
            ..id
        };
        assert_ne!(
            file_key_from_parts("wgpu_vulkan_test", device_changed, "0.1.0", false, &refs),
            base
        );
        assert_ne!(
            file_key_from_parts("wgpu_vulkan_test", id, "0.1.1", false, &refs),
            base
        );
    }

    #[test]
    fn envelope_validates_magic_version_length_checksum_and_key() {
        let key = 0x1234_5678_9abc_def0;
        let payload = b"driver-blob-bytes";
        let env = encode_envelope(key, payload);
        assert_eq!(env.len(), HEADER_BYTES + payload.len());
        assert_eq!(&env[0..8], MAGIC);
        assert_eq!(decode_envelope(&env, key), Ok(payload.as_slice()));

        // Truncated header and truncated payload.
        assert_eq!(decode_envelope(&env[..10], key), Err(ColdReason::Envelope));
        assert_eq!(
            decode_envelope(&env[..env.len() - 1], key),
            Err(ColdReason::Envelope)
        );

        // Wrong magic.
        let mut bad_magic = env.clone();
        bad_magic[7] = b'2';
        assert_eq!(decode_envelope(&bad_magic, key), Err(ColdReason::Envelope));

        // Wrong version.
        let mut bad_ver = env.clone();
        bad_ver[8] = 2;
        assert_eq!(decode_envelope(&bad_ver, key), Err(ColdReason::Envelope));

        // Bit-flipped payload.
        let mut bad_payload = env.clone();
        let last = bad_payload.len() - 1;
        bad_payload[last] ^= 0x01;
        assert_eq!(
            decode_envelope(&bad_payload, key),
            Err(ColdReason::Envelope)
        );

        // Wrong key on an otherwise intact envelope.
        assert_eq!(decode_envelope(&env, key ^ 1), Err(ColdReason::Key));

        // Empty payload is refused.
        let empty = encode_envelope(key, &[]);
        assert_eq!(decode_envelope(&empty, key), Err(ColdReason::Envelope));
    }
}

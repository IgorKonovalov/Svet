#!/usr/bin/env bash
# Builds the Tracy profiler at the version the fly-through's `profiler-tracy` feature speaks
# (ADR-0092 Alternative A): `tracy-client-sys` 0.29.0 vendors Tracy's client v0.14.0, protocol
# 82, and a viewer of another version refuses the connection. Everything it downloads is a
# tagged or commit-pinned tarball checked against the sha256 below: Tracy's source, CMake's
# official Linux binary (CMake is not on this box's PATH), and every dependency Tracy's CMake
# would otherwise fetch by git (CPM), handed to CPM as local sources with CMake's downloads
# off. No distro package is installed; the system libraries it links (Wayland, EGL,
# xkbcommon, D-Bus, freetype, pugixml, libcurl) must already be there, and a missing one is
# listed and the build stops.
#
# On Windows (Git Bash, MSYS or Cygwin, told apart by `uname -s`) nothing is built: the script
# downloads Tracy's official prebuilt release archive for the same version, checks it against
# the sha256 below (the same digest GitHub publishes for the asset), and extracts the binaries
# into DIR/bin with `unzip` or, when Git Bash has none, PowerShell's Expand-Archive. That path
# has not been run on a Windows machine yet; only its dry run has been read.
#
# Usage: scripts/install-tracy.sh [--tools-only] [--jobs N] [--prefix DIR] [--dry-run]
#   --tools-only  builds tracy-capture and tracy-csvexport only (no GUI, no GUI libraries);
#                 on Windows, installs only those two from the archive
#   --jobs N      parallel build jobs (Linux only)
#   --prefix DIR  default ~/.local/opt/tracy-0.14.0; binaries land in DIR/bin
#   --dry-run     prints every pin (URL and sha256) and the prefix, checks and downloads
#                 nothing, and exits 0
#
# The binaries: DIR/bin/tracy-profiler (the GUI viewer), tracy-capture (records a run to a
# .tracy file headless), tracy-csvexport (reads a .tracy file as CSV); `.exe` on Windows. The
# fly-through:
#   cargo build --release -p flythrough --features profiler-tracy
# then start it; the viewer connects to 127.0.0.1 (port 8086).
set -euo pipefail

TRACY_VERSION=0.14.0
TRACY_SHA=a932cf2a90adbf63f87b449fa4374a52f18a36c4a3858d4d69d3e75d62fa5f6a
CMAKE_VERSION=3.31.12
CMAKE_SHA=0dc2e9a6860f06bf10bd8fadc03e35d9eeb4df46e33763a7e480e987758f385c
# Windows: the release's prebuilt archive; its binaries sit at the archive's top level.
TRACY_WIN_URL="https://github.com/wolfpld/tracy/releases/download/v$TRACY_VERSION/windows-$TRACY_VERSION.zip"
TRACY_WIN_SHA=2b4b013b52a6473ff699c6e018566ad70e3098a14967c384d014c2c24dcf8167

prefix="$HOME/.local/opt/tracy-$TRACY_VERSION"
jobs=4
gui=1
dry_run=0
while [ $# -gt 0 ]; do
  case "$1" in
    --tools-only) gui=0 ;;
    --jobs) jobs="$2"; shift ;;
    --prefix) prefix="$2"; shift ;;
    --dry-run) dry_run=1 ;;
    *) echo "install-tracy: unknown argument $1" >&2; exit 2 ;;
  esac
  shift
done

# CPM's package name, its pinned tarball, the tarball's sha256; tools first, then the GUI's.
TOOL_DEPS=(
  "capstone https://github.com/capstone-engine/capstone/archive/refs/tags/6.0.0-Alpha10.tar.gz af09851f76656d97f12e44f7224bd1066ea441da6efa91dd9c8d53837e8e15d5"
  "zstd https://github.com/facebook/zstd/archive/refs/tags/v1.5.7.tar.gz 37d7284556b20954e56e1ca85b80226768902e2edabd3b649e9e72c0c9012ee3"
  "PPQSort https://github.com/GabTux/PPQSort/archive/refs/tags/v1.0.6.tar.gz 12d9c05363fa3d36f4916a78f1c7e237748dfe111ef44b8b7a7ca0f3edad44da"
  # PPQSort's own CMake asks CPM for it.
  "PackageProject.cmake https://github.com/TheLartians/PackageProject.cmake/archive/refs/tags/v1.11.1.tar.gz 63f07c6814e9e39e0a21131be0a8093507bd9b0c5d3ff6ca113cb890a26f6ed2"
  "json https://github.com/nlohmann/json/archive/refs/tags/v3.12.0.tar.gz 4b92eb0c06d10683f7447ce9406cb97cd4b453be18d7279320f7b2f025c10187"
)
GUI_DEPS=(
  "ImGui https://github.com/ocornut/imgui/archive/refs/tags/v1.92.9b-docking.tar.gz 90ded916bd57db2e0e171b6b098940a47c6f5042725dcdc67fb19940ca8bfdcc"
  "nfd https://github.com/btzy/nativefiledialog-extended/archive/3cd252a8f7ca32419b1ca235c2990ba6a0ecba7c.tar.gz 3ea216a6f7cac2fefbd7dc1ce1deebf623a7f7d3022ee1d00277faccf2abd634"
  "md4c https://github.com/mity/md4c/archive/65c6c9d72cebd9a731aaa5597414ce04d9ea5de3.tar.gz e69592e2cea567fefb06b22013297f51a27197b1507e36a4896b8376c040a808"
  "base64 https://github.com/aklomp/base64/archive/refs/tags/v0.5.2.tar.gz 723a0f9f4cf44cf79e97bcc315ec8f85e52eb104c8882942c3f2fba95acc080d"
  "tidy https://github.com/htacg/tidy-html5/archive/refs/tags/5.8.0.tar.gz 59c86d5b2e452f63c5cdb29c866a12a4c55b1741d7025cf2f3ce0cde99b0660e"
  "usearch https://github.com/unum-cloud/usearch/archive/refs/tags/v2.26.0.tar.gz 40b84ab3f7078785dd545843da4097f81a74a6b8e36cc9fd8374fd1f0b68dc30"
  "wayland-protocols https://gitlab.freedesktop.org/wayland/wayland-protocols/-/archive/1.47/wayland-protocols-1.47.tar.gz dd2df14ab5f41038257aaedcc4b5fb9ac0ee018f3f0f94af9097028e60d33223"
)
# The git submodules a dependency's build reads, which a tarball leaves out: the package, the
# path inside it, the submodule's commit as a tarball, its sha256.
SUBMODULES=(
  "nfd 3ps/wayland-protocols https://gitlab.freedesktop.org/wayland/wayland-protocols/-/archive/88223018d1b578d0d8869866da66d9608e05f928/wayland-protocols-88223018d1b578d0d8869866da66d9608e05f928.tar.gz 55a45095c05b2062d9efd63ce5325634b6a7c8b56d25ee5ac98a50231962cfe0"
)
# The patches Tracy's CMake asks CPM to apply (cmake/vendor.cmake) that CPM skips for a local
# source it adds as a subdirectory, applied here. ImGui's (a download-only package) CPM
# still applies itself.
declare -A PATCHES=(
  [PPQSort]="ppqsort-nodebug.patch ppqsort-semaphore.patch"
  [tidy]="tidy-cmake.patch"
)

case "$(uname -s)" in
  MINGW* | MSYS* | CYGWIN*) windows=1 ;;
  *) windows=0 ;;
esac
win_bins=(tracy-capture.exe tracy-csvexport.exe)
if [ "$gui" = 1 ]; then win_bins+=(tracy-profiler.exe); fi

if [ "$dry_run" = 1 ]; then
  echo "install-tracy: dry run; nothing is checked, downloaded or built"
  echo "  prefix:  $prefix (binaries in $prefix/bin)"
  if [ "$windows" = 1 ]; then
    echo "  tracy    v$TRACY_VERSION prebuilt  $TRACY_WIN_URL  sha256 $TRACY_WIN_SHA"
    echo "  installs: ${win_bins[*]}"
  else
    echo "  tracy    v$TRACY_VERSION source  https://github.com/wolfpld/tracy/archive/refs/tags/v$TRACY_VERSION.tar.gz  sha256 $TRACY_SHA"
    echo "  cmake    $CMAKE_VERSION  https://github.com/Kitware/CMake/releases/download/v$CMAKE_VERSION/cmake-$CMAKE_VERSION-linux-x86_64.tar.gz  sha256 $CMAKE_SHA"
    dry_deps=("${TOOL_DEPS[@]}")
    if [ "$gui" = 1 ]; then dry_deps+=("${GUI_DEPS[@]}"); fi
    for d in "${dry_deps[@]}"; do
      read -r name url sha <<<"$d"
      echo "  cpm      $name  $url  sha256 $sha"
    done
    if [ "$gui" = 1 ]; then
      for m in "${SUBMODULES[@]}"; do
        read -r pkg path murl msha <<<"$m"
        echo "  submodule $pkg/$path  $murl  sha256 $msha"
      done
    fi
  fi
  exit 0
fi

if [ "$windows" = 1 ]; then
  missing=()
  for tool in curl sha256sum; do
    command -v "$tool" >/dev/null || missing+=("$tool (command)")
  done
  if ! command -v unzip >/dev/null && ! command -v powershell.exe >/dev/null; then
    missing+=("unzip or powershell.exe (command)")
  fi
  if [ ${#missing[@]} -gt 0 ]; then
    echo "install-tracy: missing from the system:" >&2
    printf '  %s\n' "${missing[@]}" >&2
    exit 1
  fi
  work="$prefix/build"
  mkdir -p "$work/dl" "$prefix/bin"
  file="$work/dl/windows-$TRACY_VERSION.zip"
  if [ ! -f "$file" ]; then
    curl -fsSL -o "$file.part" "$TRACY_WIN_URL"
    mv "$file.part" "$file"
  fi
  if ! echo "$TRACY_WIN_SHA  $file" | sha256sum --check --status; then
    echo "install-tracy: sha256 mismatch for $TRACY_WIN_URL (got $(sha256sum "$file" | cut -c1-64))" >&2
    rm -f "$file"
    exit 1
  fi
  stage="$work/windows"
  rm -rf "$stage"
  mkdir -p "$stage"
  if command -v unzip >/dev/null; then
    unzip -q -o "$file" -d "$stage"
  else
    powershell.exe -NoProfile -Command "Expand-Archive -LiteralPath '$(cygpath -w "$file")' -DestinationPath '$(cygpath -w "$stage")' -Force"
  fi
  for bin in "${win_bins[@]}"; do
    install -m 755 "$stage/$bin" "$prefix/bin/$bin"
    echo "install-tracy: $prefix/bin/$bin"
  done
  echo "install-tracy: Tracy v$TRACY_VERSION in $prefix/bin"
  exit 0
fi

# What the build needs from the system, checked before anything is downloaded.
missing=()
for tool in c++ cc make pkg-config curl tar sha256sum patch; do
  command -v "$tool" >/dev/null || missing+=("$tool (command)")
done
if [ "$gui" = 1 ]; then
  command -v wayland-scanner >/dev/null || missing+=("wayland-scanner (command)")
  for module in egl wayland-egl wayland-cursor xkbcommon wayland-client dbus-1 freetype2 \
    pugixml "libcurl >= 7.87.0"; do
    pkg-config --exists "$module" 2>/dev/null || missing+=("$module (pkg-config)")
  done
fi
if [ ${#missing[@]} -gt 0 ]; then
  echo "install-tracy: missing from the system, install them and run again:" >&2
  printf '  %s\n' "${missing[@]}" >&2
  exit 1
fi

work="$prefix/build"
mkdir -p "$work/dl" "$prefix/bin"

# Downloads $2 to dl/$1.tar.gz unless already there, checks it against $3, and extracts it
# to a fresh src/$1 ($1 may name a path inside another package's source).
fetch() {
  local name="$1" url="$2" sha="$3" file="$work/dl/${1//\//_}.tar.gz"
  if [ ! -f "$file" ]; then
    curl -fsSL -o "$file.part" "$url"
    mv "$file.part" "$file"
  fi
  if ! echo "$sha  $file" | sha256sum --check --status; then
    echo "install-tracy: $name: sha256 mismatch for $url (got $(sha256sum "$file" | cut -c1-64))" >&2
    rm -f "$file"
    exit 1
  fi
  rm -rf "$work/src/$name"
  mkdir -p "$work/src/$name"
  tar -xzf "$file" -C "$work/src/$name" --strip-components=1
}

fetch cmake "https://github.com/Kitware/CMake/releases/download/v$CMAKE_VERSION/cmake-$CMAKE_VERSION-linux-x86_64.tar.gz" "$CMAKE_SHA"
cmake="$work/src/cmake/bin/cmake"
fetch tracy "https://github.com/wolfpld/tracy/archive/refs/tags/v$TRACY_VERSION.tar.gz" "$TRACY_SHA"
tracy="$work/src/tracy"

deps=("${TOOL_DEPS[@]}")
if [ "$gui" = 1 ]; then deps+=("${GUI_DEPS[@]}"); fi
cpm=()
for d in "${deps[@]}"; do
  read -r name url sha <<<"$d"
  fetch "$name" "$url" "$sha"
  for p in ${PATCHES[$name]:-}; do
    patch -d "$work/src/$name" -p1 --quiet <"$tracy/cmake/$p"
  done
  for m in "${SUBMODULES[@]}"; do
    read -r pkg path murl msha <<<"$m"
    if [ "$pkg" = "$name" ]; then fetch "$name/$path" "$murl" "$msha"; fi
  done
  cpm+=("-DCPM_${name}_SOURCE=$work/src/$name")
done

# One configure and build per tool, out of tree; CPM takes the sources above, and CMake may
# download nothing.
build() {
  local dir="$1" bin="$2"
  # A fresh tree: the sources are extracted fresh above, and a kept tree's stamps would skip
  # CPM's patch step on them.
  rm -rf "$work/out/$dir"
  "$cmake" -S "$tracy/$dir" -B "$work/out/$dir" -DCMAKE_BUILD_TYPE=Release \
    -DFETCHCONTENT_FULLY_DISCONNECTED=ON -DCPM_USE_LOCAL_PACKAGES=OFF \
    -DCPM_DONT_CREATE_PACKAGE_LOCK=ON "${cpm[@]}" >"$work/out-$dir.log" 2>&1 || {
    echo "install-tracy: configuring $dir failed; see $work/out-$dir.log" >&2
    exit 1
  }
  "$cmake" --build "$work/out/$dir" --parallel "$jobs" >>"$work/out-$dir.log" 2>&1 || {
    echo "install-tracy: building $dir failed; see $work/out-$dir.log" >&2
    exit 1
  }
  install -m 755 "$work/out/$dir/$bin" "$prefix/bin/$bin"
  echo "install-tracy: $prefix/bin/$bin"
}

build capture tracy-capture
build csvexport tracy-csvexport
if [ "$gui" = 1 ]; then build profiler tracy-profiler; fi
echo "install-tracy: Tracy v$TRACY_VERSION in $prefix/bin"

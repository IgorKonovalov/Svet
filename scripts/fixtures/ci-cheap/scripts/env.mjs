// Seeded for scripts/ci-cheap.mjs: passes only with the workflow's and the step's env.
const want = { SEEDED_GLOBAL: "from-workflow", SEEDED_STEP: "from-step", SEEDED_OS: "unmatched" };
for (const [k, v] of Object.entries(want)) {
  if (process.env[k] !== v) {
    console.log(`${k}=${process.env[k]}, want ${v}`);
    process.exit(1);
  }
}

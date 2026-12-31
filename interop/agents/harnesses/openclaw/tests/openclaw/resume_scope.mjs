// Whether a turn marked under one scope resumes under it, and under another.
const all = Object.values(await import(process.argv[2]));
const named = (name) => all.find((it) => typeof it === "function" && it.name === name);
const scope = (value) => (process.env.OPENCLAW_GATEWAY_RESTART_RESUME_SCOPE = value);
const isOut = named("isRestartResumeEntryOutOfScope");
scope("one");
const entry = { resumeAfterRestart: named("createRestartResumeMarker")({}) };
const same = isOut(entry);
scope("two");
console.log(JSON.stringify({ same: !same, another: !isOut(entry) }));

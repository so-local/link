// Local Link's answer to OpenClaw's boot question on a Mac, loaded into
// each of OpenClaw's Node processes with NODE_OPTIONS=--require. The
// OpenClaw adapter's src/workarounds/boot_identity.rs says why. It
// answers one call, spawnSync(PIN.file, PIN.args), with the value Link
// hands in through PIN.variable, and passes every other call through.
// OpenClaw starts some of its own processes with their preloads taken from
// NODE_OPTIONS, and some with neither those nor PIN.variable. They ask
// too, so a Node this one starts is given both again.
"use strict";

const PIN = /*PIN*/null;
const childProcess = require("node:child_process");
const spawnSync = childProcess.spawnSync;

function asked(file, args) {
  return (
    file === PIN.file &&
    Array.isArray(args) &&
    args.length === PIN.args.length &&
    args.every((arg, i) => arg === PIN.args[i])
  );
}

const REQUIRED = `--require "${__filename}"`;

// The variables a process of `file` lacks, given its own `read` by name:
// this preload and the boot's identity, where it's this Node.
function lacking(file, read) {
  const value = process.env[PIN.variable];
  if (!value || file !== process.execPath) return [];
  const options = read("NODE_OPTIONS") || "";
  const lacks = [];
  if (!options.includes(REQUIRED)) {
    lacks.push(["NODE_OPTIONS", options ? `${options} ${REQUIRED}` : REQUIRED]);
  }
  if (!read(PIN.variable)) lacks.push([PIN.variable, value]);
  return lacks;
}

// Every way to start a process but spawnSync's comes here, its variables
// as NAME=value.
const start = childProcess.ChildProcess.prototype.spawn;
childProcess.ChildProcess.prototype.spawn = function (options) {
  const pairs = options && options.envPairs;
  if (!Array.isArray(pairs)) return start.apply(this, arguments);
  const named = (name) => (pair) => pair.startsWith(name + "=");
  const read = (name) => pairs.findLast(named(name))?.slice(name.length + 1);
  const lacks = lacking(options.file, read);
  if (lacks.length === 0) return start.apply(this, arguments);
  const kept = pairs.filter((pair) => !lacks.some(([name]) => named(name)(pair)));
  const envPairs = [...kept, ...lacks.map(([name, value]) => `${name}=${value}`)];
  return start.call(this, { ...options, envPairs });
};

childProcess.spawnSync = function (file, args, options) {
  const value = process.env[PIN.variable];
  if (!value || !asked(file, args)) {
    const env = options && options.env;
    const lacks = env ? lacking(file, (name) => env[name]) : [];
    if (lacks.length > 0) {
      const given = { ...options, env: { ...env, ...Object.fromEntries(lacks) } };
      return spawnSync.call(this, file, args, given);
    }
    return spawnSync.apply(this, arguments);
  }
  const text = value + "\n";
  const encoding = options && options.encoding;
  const stdout =
    typeof encoding === "string" && encoding !== "buffer" ? text : Buffer.from(text);
  return { pid: 0, output: [null, stdout, null], stdout, stderr: null, status: 0, signal: null };
};

// ES modules' named imports of node:child_process see the wrapper too.
require("node:module").syncBuiltinESMExports();

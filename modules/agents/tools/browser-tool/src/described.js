// What part `n` of the last read is now: its kind and the page's name for
// it, the page's address, and `same`, which only this part of this very
// page has. Run in the tool's own world, as a function of `n`. Null when
// the part is gone.
((n) => {
  const e = (globalThis.__linkParts || [])[n];
  if (!e || !globalThis.__linkOf(e, 'isConnected') ||
    !globalThis.__linkOf(globalThis.__linkOf(e, 'ownerDocument'), 'defaultView')) return null;
  const ids = (globalThis.__linkIds ??= { of: new WeakMap(), last: 0 });
  if (!ids.of.has(e)) ids.of.set(e, ++ids.last);
  const [kind, name] = globalThis.__linkCalled(e);
  return { kind, name, url: location.href, same: `${performance.timeOrigin}/${ids.of.get(e)}` };
})

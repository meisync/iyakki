// The phone's list of computers (OWNER-BUGS #16, KI-5947, F-MOB-154): plain functions with no page, tested by test/computerlist.test.mjs.
// One entry per computer: the same machine reached by a name, name.local or an IP is one entry that keeps all its addresses.
'use strict';
(function (root) {
  const isPin = (p) => /^[0-9a-f]{64}$/.test(String(p || '').toLowerCase());
  /** What makes two entries one computer: the fingerprint; with none, the id. */
  const keyOf = (c) => (isPin(c.pin) ? 'pin:' + String(c.pin).toLowerCase() : 'id:' + c.id);
  const uniq = (a, b) => [...new Set([...(a || []), ...(b || [])])];

  /** `old` is kept in front (its id, its order of addresses, its link); `add` brings new addresses and what old lacks. */
  function merge(old, add) {
    return { ...add, ...old, linked: !!(old.linked || add.linked), direct: uniq(old.direct, add.direct), vpn: uniq(old.vpn, add.vpn), custom: old.custom || add.custom, view: old.view || add.view, name: old.name || add.name };
  }

  /** Put `c` in the list: an entry with the same fingerprint (or id) is merged with it, never a second tile. */
  function add(list, c) {
    const k = keyOf(c);
    const at = list.findIndex((x) => x.id === c.id || keyOf(x) === k);
    if (at < 0) return [...list, c];
    const out = list.slice();
    // an entry saved again under its own id is a replacement (a changed name, view or pin); another entry's twin is a merge
    out[at] = out[at].id === c.id ? { ...c, direct: uniq(c.direct, []), vpn: uniq(c.vpn, []) } : merge(out[at], c);
    return out.filter((x, i) => i === at || (x.id !== c.id && keyOf(x) !== k));
  }

  /** Merge entries that are one computer; the one with a link leads. */
  function dedupe(list) {
    const out = [];
    for (const c of list) {
      const at = out.findIndex((x) => keyOf(x) === keyOf(c));
      if (at < 0) out.push(c);
      else out[at] = out[at].linked || !c.linked ? merge(out[at], c) : merge(c, out[at]);
    }
    return out;
  }

  /** Forget `c`: the new list, and the [address, fingerprint] pairs whose stored state in the shell may go (none that another entry still uses). */
  function forgetPlan(list, c) {
    const rest = list.filter((x) => x.id !== c.id);
    const twin = rest.some((x) => keyOf(x) === keyOf(c));
    const used = new Set(rest.flatMap((x) => x.direct || []));
    const shell = twin ? [] : (c.direct || []).filter((a) => !used.has(a)).map((a) => [a, c.pin || '']);
    return { list: rest, shell };
  }

  const api = { keyOf, merge, add, dedupe, forgetPlan };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.IyakkiComputerList = api;
})(typeof window !== 'undefined' ? window : globalThis);

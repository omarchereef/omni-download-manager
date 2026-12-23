// Which browser extensions may control ODM. Each one makes its own secret token and the user approves it once.
const crypto = require('crypto');

const hash = (t) => crypto.createHash('sha256').update(String(t)).digest('hex');

class Pairing {
  // ask({ browser, origin }) → Promise<boolean>; list: [{ id, browser, origin, added }] (saved with the settings)
  constructor({ list, save, ask }) {
    this.list = list; this.save = save; this.ask = ask;
    this.pending = '';           // hash waiting for the user's answer (one question at a time)
    this.blocked = new Set();    // refused until ODM restarts: hashes and origins
  }

  allowed(token) { return !!token && this.list.some((x) => x.id === hash(token)); }

  // Called again and again by the extension until the answer is no longer "pending"
  request({ token, browser }, origin) {
    if (!/^[0-9a-f]{64}$/.test(token || '')) throw new Error('Bad pairing request');
    const id = hash(token);
    if (this.allowed(token)) return { status: 'allowed' };
    if (this.blocked.has(id) || (origin && this.blocked.has(origin))) return { status: 'blocked' };
    if (this.pending) return { status: this.pending === id ? 'pending' : 'busy' };
    this.pending = id;
    const name = String(browser || 'A browser').replace(/[^\w .-]/g, '').slice(0, 40);
    Promise.resolve(this.ask({ browser: name, origin })).catch(() => false).then((ok) => {
      this.pending = '';
      if (ok) { this.list.push({ id, browser: name, origin, added: Date.now() }); this.save(); }
      else { this.blocked.add(id); if (origin) this.blocked.add(origin); }
    });
    return { status: 'pending' };
  }

  clear() { this.list.length = 0; this.blocked.clear(); this.save(); }
}

module.exports = { Pairing };

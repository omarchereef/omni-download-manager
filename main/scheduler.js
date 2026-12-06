// Queue scheduler: start/stop the main queue at set times, then optionally exit / sleep / shut down.
const { spawn } = require('child_process');

class Scheduler {
  constructor(manager, getSettings, hooks = {}) {
    this.m = manager;
    this.get = getSettings;
    this.hooks = hooks;
    this.lastStartKey = '';
    this.lastStopKey = '';
    this.startedBySchedule = false;
    this.timer = setInterval(() => this.tick(), 15000);
    manager.on('queueDone', () => this.onQueueDone());
  }

  tick() {
    const s = this.get().scheduler || {};
    if (!s.enabled) return;
    const now = new Date();
    const hm = `${String(now.getHours()).padStart(2, '0')}:${String(now.getMinutes()).padStart(2, '0')}`;
    const day = now.getDay();
    const dateKey = now.toDateString();
    const dayOk = s.mode === 'once' ? (!s.date || s.date === now.toISOString().slice(0, 10)) : (s.days || []).includes(day);
    if (dayOk && s.startTime === hm && this.lastStartKey !== dateKey + hm) {
      this.lastStartKey = dateKey + hm;
      this.startedBySchedule = true;
      this.m.startQueue();
      this.hooks.notify && this.hooks.notify('Scheduler', 'Main queue started');
    }
    if (s.stopEnabled && s.stopTime === hm && this.lastStopKey !== dateKey + hm) {
      this.lastStopKey = dateKey + hm;
      this.m.stopQueue();
      this.hooks.notify && this.hooks.notify('Scheduler', 'Main queue stopped');
    }
  }

  onQueueDone() {
    const s = this.get().scheduler || {};
    const action = s.afterDone || 'nothing';
    if (!this.startedBySchedule && !s.applyToManual) return;
    this.startedBySchedule = false;
    if (s.mode === 'once') { s.enabled = false; this.hooks.save && this.hooks.save(); }
    if (action === 'nothing') return;
    this.hooks.notify && this.hooks.notify('Queue finished', action === 'exit' ? 'Closing ODM…' : `Your PC will ${action === 'sleep' ? 'sleep' : 'shut down'} in 60 seconds.`);
    setTimeout(() => {
      if (action === 'exit') this.hooks.quit && this.hooks.quit();
      else if (process.platform === 'win32') {
        if (action === 'shutdown') spawn('shutdown', ['/s', '/t', '0'], { windowsHide: true, detached: true });
        if (action === 'sleep') spawn('rundll32.exe', ['powrprof.dll,SetSuspendState', '0,1,0'], { windowsHide: true, detached: true });
      }
    }, action === 'exit' ? 3000 : 60000);
  }
}

module.exports = { Scheduler };

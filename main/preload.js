const { contextBridge, ipcRenderer, webUtils } = require('electron');

contextBridge.exposeInMainWorld('odm', {
  invoke: (ch, ...args) => ipcRenderer.invoke(ch, ...args),
  on: (ch, cb) => {
    const fn = (_e, data) => cb(data);
    ipcRenderer.on(ch, fn);
    return () => ipcRenderer.removeListener(ch, fn);
  },
  pathForFile: (f) => (webUtils && webUtils.getPathForFile ? webUtils.getPathForFile(f) : ''),
});

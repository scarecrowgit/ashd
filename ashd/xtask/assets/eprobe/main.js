// `cargo xtask mru` (ELECTRON=…): an Electron window that makes itself fullscreen after
// EPROBE_FULLSCREEN ms ("start": right away) like the Claude desktop app, and can
// re-activate itself on focus events (EPROBE_REACT="blur:focus,focus:show,..." event:action,
// actions: focus show steal).
const { app, BrowserWindow } = require('electron');
app.setName('eprobe');
app.whenReady().then(() => {
  const win = new BrowserWindow({ width: 800, height: 600, backgroundColor: '#204060', title: 'eprobe' });
  win.loadURL('data:text/html,<body style="background:%23204060;color:white;font:40px sans-serif">electron probe</body>');
  const fs = process.env.EPROBE_FULLSCREEN;
  if (fs === 'start') win.setFullScreen(true);
  else if (fs) setTimeout(() => win.setFullScreen(true), parseInt(fs, 10));
  const acts = { focus: () => win.focus(), show: () => win.show(), steal: () => app.focus({ steal: true }) };
  for (const ev of ['blur', 'focus']) {
    win.on(ev, () => {
      console.log(ev, Date.now());
      for (const r of (process.env.EPROBE_REACT || '').split(',').filter(Boolean)) {
        const [e, a] = r.split(':');
        if (e === ev) { console.log('react', ev, a); acts[a](); }
      }
    });
  }
});

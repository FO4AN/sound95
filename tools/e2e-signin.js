// Signing in and staying signed in, inside the real webview against the mock server.
// tools/e2e-signin.sh runs it twice: the second start has lost its saved session, the
// way versions up to 0.6.1 lost it, and only SoundCloud's own cookie is left.
(async () => {
  const invoke = window.__TAURI__.core.invoke;
  const pending = [];
  const log = async (m) => {
    pending.push(m);
    try {
      while (pending.length) {
        await invoke('api_get', { target: `/__report?m=${encodeURIComponent(pending[0])}` });
        pending.shift();
      }
    } catch { /* no session to report with yet */ }
  };
  let failures = 0;
  const sleep = (ms) => new Promise((r) => { setTimeout(r, ms); });
  const check = async (fn, name, ms = 8000) => {
    const end = Date.now() + ms;
    while (!(await fn())) {
      if (Date.now() > end) { failures += 1; await log(`FAIL ${name}`); return; }
      await sleep(50);
    }
    await log(`PASS ${name}`);
  };
  const $ = (s) => document.querySelector(s);
  const byText = (sel, text) => [...document.querySelectorAll(sel)].find((n) => n.textContent.trim().startsWith(text));
  const click = async (sel, text) => {
    const end = Date.now() + 8000;
    while (!byText(sel, text)) {
      if (Date.now() > end) throw new Error(`no "${text}"`);
      await sleep(50);
    }
    byText(sel, text).click();
  };
  const me = () => invoke('api_get', { target: '/me' }).then((r) => r.username, (e) => e.code);
  const loggedIn = () => $('#account-button').textContent.includes('flint95');
  document.documentElement.style.pointerEvents = 'none';

  try {
    if (localStorage.getItem('e2e.second')) {
      await check(loggedIn, 'a lost session comes back at the next start', 15000);
      await check(() => !$('.dialog'), 'nothing asks to log in');
      const { shown } = await invoke('api_get', { target: '/__signin' });
      await check(() => shown === 1, 'the sign-in page was only ever shown once');
      await check(() => byText('.greeting', 'Welcome back, flint95'), 'home greets the user');
      await log('SHOT signin-home');
      await sleep(1200);

      // A click on a row's number plays it, and the artwork opens Now Playing.
      document.querySelector('.row:not(.blocked) .num').click();
      await check(() => $('#np-title').textContent !== 'Nothing playing' && $('#np-art img'), 'a row number plays the track');
      await check(() => document.documentElement.style.getPropertyValue('--h1') !== '', 'the light takes its colours from the artwork');
      $('#np-art').click();
      await check(() => $('.now h1')?.textContent === $('#np-title').textContent, 'the artwork opens Now Playing');
      await sleep(1500);
      await log('SHOT signin-now');
      await sleep(1200);
      document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
      await check(() => !$('.now') && !$('#workspace').inert, 'Escape closes Now Playing');
      await click('.tree-item', 'Discover');
      await check(() => byText('.genres button', 'House'), 'discover opens');
      await sleep(900);
      await log('SHOT signin-discover');
      await sleep(900);

      // Log Off is the one thing that makes SoundCloud forget.
      byText('.menu-title', 'File').dispatchEvent(new MouseEvent('mousedown', { bubbles: true }));
      await click('.menu-item', 'Log Off');
      await check(() => $('#account-button').textContent.includes('Log In'), 'Log Off logs off');
      const back = await invoke('resume');
      await check(() => !back.logged_on && !localStorage.getItem('sound95.account'), 'Log Off is not undone');
      $('#account-button').click();
      await click('.dialog button', 'Log In');
      await check(loggedIn, 'logging in again works', 15000);
      await log(`RESULT failures=${failures}`);
      return;
    }

    await check(() => byText('.dialog h2', 'Your music, right here'), 'the first start asks to log in', 15000);
    await sleep(1500);
    await click('.dialog button', 'Log In');
    await check(loggedIn, 'signing in works', 15000);
    await click('.welcome button', 'Continue');
    await click('.welcome button', 'Continue');
    await click('.welcome button', 'Get Started');

    // SoundCloud has a bad moment just as the session runs out.
    await invoke('api_get', { target: '/__fail?n=99' });
    await invoke('api_get', { target: '/__expire' });
    await check(async () => (await me()) === 'not_renewed', 'a renewal that goes wrong says so', 30000);
    const asked = Date.now();
    const again = await me();
    await check(() => again === 'not_renewed' && Date.now() - asked < 1500, 'and is not tried again right away');
    const status = await invoke('status');
    await check(() => status.logged_on && !$('.dialog'), 'and does not cost the login');
    await click('.tree-item', 'Following');
    await check(() => byText('.dialog h2', 'Welcome back, flint95') && byText('.dialog button', 'Use Another Account'), 'it offers to log in again, by name', 40000);
    await click('.dialog button', 'Cancel');
    await check(() => byText('.connecting', 'Logging you back in'), 'the page says it is still trying');
    await invoke('api_get', { target: '/__fail?n=0' });
    await click('.connecting button', 'Try Now');
    await check(loggedIn, 'the session renews once SoundCloud is back', 30000);
    await check(() => !$('.dialog'), 'without signing in again');
    localStorage.setItem('e2e.second', '1');
    await log(`RESULT failures=${failures}`);
    // A real exit, since WebView2 saves its cookies as it closes.
    await invoke('quit');
  } catch (e) {
    await log(`FAIL aborted: ${e.message}`);
    await log(`RESULT failures=${failures + 1}`);
  }
})();

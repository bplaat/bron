/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

macro_rules! ipc_script {
    () => {
        r#"try { window.ipc = new EventTarget(); } catch (e) {
  window.ipc = { _h: {},
    addEventListener(t, l) { (this._h[t] = this._h[t] || []).push(l); },
    removeEventListener(t, l) { this._h[t] = (this._h[t] || []).filter(x => x !== l); },
    dispatchEvent(e) { (this._h[e.type] || []).forEach(l => l(e)); return true; }
  };
}
if (window.webkit) {
  window.ipc.postMessage = m =>
    window.webkit.messageHandlers.ipc.postMessage(typeof m !== 'string' ? JSON.stringify(m) : m);
} else {
  window.ipc.postMessage = m =>
    (window.bwebview || window.chrome.webview).postMessage('i' + (typeof m !== 'string' ? JSON.stringify(m) : m));
}
"#
    };
}

// Forwards console calls, uncaught errors, and unhandled rejections to the log crate, the
// original console methods still log to the developer tools.
#[cfg(feature = "log")]
macro_rules! console_script {
    () => {
        r#"(() => {
  const format = arg => {
    if (typeof arg === 'string') return arg;
    if (arg instanceof Error) return arg.stack || String(arg);
    try {
      const json = JSON.stringify(arg);
      return json !== undefined ? json : String(arg);
    } catch (e) {
      return String(arg);
    }
  };
  const send = (level, args) => {
    const msg = level + args.map(format).join(' ');
    if (window.webkit) {
      window.webkit.messageHandlers.console.postMessage(msg);
    } else {
      (window.bwebview || window.chrome.webview).postMessage('c' + msg);
    }
  };
  for (const name of ['error', 'warn', 'info', 'debug', 'trace', 'log']) {
    const original = window.console[name];
    window.console[name] = (...args) => {
      send(name.charAt(0), args);
      original.apply(window.console, args);
    };
  }
  window.addEventListener('error', event => send('e', [event.error || event.message]));
  window.addEventListener('unhandledrejection', event => send('e', ['Unhandled rejection:', event.reason]));
})();
"#
    };
}

/// Log a message of the console script, which starts with its level character.
#[cfg(feature = "log")]
pub(crate) fn log_console(message: &str) {
    let mut chars = message.chars();
    let level = match chars.next() {
        Some('e') => log::Level::Error,
        Some('w') => log::Level::Warn,
        Some('i' | 'l') => log::Level::Info,
        Some('d') => log::Level::Debug,
        Some('t') => log::Level::Trace,
        _ => return,
    };
    log::log!(target: "bwebview::console", level, "{}", chars.as_str());
}

cfg_select! {
    feature = "log" => {
        pub(crate) const IPC_SCRIPT: &str = concat!(ipc_script!(), "\n", console_script!());
    }
    _ => {
        pub(crate) const IPC_SCRIPT: &str = ipc_script!();
    }
}

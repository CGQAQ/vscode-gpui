const { window, commands } = require('vscode');

exports.activate = context => {
  const events = [], sessions = [];
  let remembered;
  context.subscriptions.push(
    window.onDidOpenBrowserTab(tab => events.push(['open', tab.url])),
    window.onDidCloseBrowserTab(tab => events.push(['close', tab.url])),
    window.onDidChangeActiveBrowserTab(tab => events.push(['active', tab?.url ?? null])),
    window.onDidChangeBrowserTabState(tab => events.push(['change', tab.url, tab.title])),
    commands.registerCommand('test.browser', async (op = 'snapshot', index, arg) => {
      const report = { ok: true };
      try {
        const tab = index === 'remembered' ? remembered : window.browserTabs[index];
        switch (op) {
          case 'snapshot': break;
          case 'remember': remembered = tab; break;
          case 'open': {
            const opened = await window.openBrowserTab(index, arg);
            report.opened = window.browserTabs.indexOf(opened);
            break;
          }
          case 'close': await tab.close(); break;
          case 'attach': {
            const session = await tab.startCDPSession();
            const slot = report.session = sessions.push(session) - 1;
            context.subscriptions.push(
              session.onDidReceiveMessage(message => events.push(['cdp', slot, message])),
              session.onDidClose(() => events.push(['detached', slot])),
            );
            break;
          }
          case 'send': {
            await sessions[index].sendMessage(arg);
            report.reply = events.findLast(([type, slot, message]) =>
              type === 'cdp' && slot === index && message.id === arg.id)?.[2];
            break;
          }
          case 'closeSession': await sessions[index].close(); break;
          default: throw new Error('Unknown fixture operation');
        }
      } catch (error) {
        report.ok = false;
        report.error = error.message;
      }
      report.tabs = window.browserTabs.map(tab => ({ url: tab.url, title: tab.title, icon: tab.icon.id }));
      report.active = window.browserTabs.indexOf(window.activeBrowserTab);
      if (remembered) report.remembered = window.browserTabs.indexOf(remembered);
      report.events = events.splice(0);
      window.showInformationMessage(JSON.stringify(report));
    }),
  );
};

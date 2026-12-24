const v = require('vscode');

exports.activate = context => {
  const handles = [], log = [];
  let provider, attributes, release;
  context.subscriptions.push(v.workspace.onDidChangeTunnels(() => log.push('changed')));
  async function run(op, value) {
    switch (op) {
      case 'open': {
        const handle = await v.workspace.openTunnel(value);
        const index = handles.push(handle) - 1;
        handle.onDidDispose(() => log.push('disposed ' + index));
        return { remote: handle.remoteAddress, local: handle.localAddress, privacy: handle.privacy, protocol: handle.protocol };
      }
      case 'mutate':
        handles[value.index].remoteAddress.port = value.port;
        return true;
      case 'close':
        await handles[value].dispose();
        return true;
      case 'attributes':
        attributes?.dispose();
        if (value) {
          attributes = v.workspace.registerPortAttributesProvider(value.selector, {
            providePortAttributes({ port }) {
              log.push(['attributes', port]);
              return new v.PortAttributes(value.action);
            },
          });
          context.subscriptions.push(attributes);
        }
        return true;
      case 'provider':
        provider?.dispose();
        if (value) {
          provider = await v.workspace.registerTunnelProvider({
            async provideTunnel(options, creation, token) {
              log.push(['provide', options, creation, token.isCancellationRequested]);
              if (value.delay) {
                v.window.showInformationMessage('"waiting"');
                await new Promise(resolve => { release = resolve; });
              }
              const closed = new v.EventEmitter();
              const result = {
                remoteAddress: options.remoteAddress, localAddress: value.localAddress,
                public: value.public, privacy: value.privacy,
                onDidDispose: closed.event,
                dispose() {
                  log.push('provider disposed');
                  closed.fire();
                  closed.dispose();
                },
              };
              context.subscriptions.push(v.commands.registerCommand('ports.end' + options.remoteAddress.port, () => result.dispose()));
              return result;
            },
          }, {});
          context.subscriptions.push(provider);
        }
        return true;
      case 'end': await v.commands.executeCommand('ports.end' + value); return true;
      case 'execute': return v.commands.executeCommand(...value);
      case 'release': release(); return true;
      case 'state': return { list: await v.workspace.tunnels, log };
      default: return false;
    }
  }
  context.subscriptions.push(v.commands.registerCommand('ports.test', async (...args) => {
    let reply;
    try { reply = await run(...args); } catch (error) { reply = { error: error.message }; }
    v.window.showInformationMessage(JSON.stringify(reply));
  }));
};

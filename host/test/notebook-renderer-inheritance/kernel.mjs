export async function activate(context) {
  globalThis.metrics = await new Promise(resolve => {
    const sub = context.onDidReceiveKernelMessage(message => {
      sub.dispose();
      resolve(message.metrics);
    });
    context.postKernelMessage('active');
  });
}

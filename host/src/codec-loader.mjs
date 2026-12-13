// Use the production npm dependencies next to dist, loaded on first use.
export async function importAMDNodeModule(name) {
  switch (name) {
    case '@vscode/iconv-lite-umd': return (await import('@vscode/iconv-lite-umd')).default;
    case 'jschardet': return (await import('jschardet')).default;
    default: throw new Error('Unknown text codec module ' + name);
  }
}

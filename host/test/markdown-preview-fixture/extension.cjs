exports.activate = () => ({
  extendMarkdownIt: md => md.use(plugin => {
    plugin.core.ruler.push('shout', state => {
      for (const token of state.tokens) {
        for (const child of token.children ?? []) child.content = child.content.replace(/:shout:/g, 'HEY');
      }
    });
  }),
});

module.exports = function stylesheetSettings(cfg) {
  const rules = cfg.get('lint', {});
  const lint = Object.fromEntries(Object.entries(rules ?? {})
    .filter(([, value]) => ['ignore', 'warning', 'error'].includes(value)));
  if (Array.isArray(rules?.validProperties)) {
    lint.validProperties = rules.validProperties.filter(name => typeof name === 'string');
  }
  return {
    validate: cfg.get('validate', true), lint,
    completion: {
      triggerPropertyValueCompletion: cfg.get('completion.triggerPropertyValueCompletion', true),
      completePropertyWithSemicolon: cfg.get('completion.completePropertyWithSemicolon', true),
    },
    hover: {
      documentation: cfg.get('hover.documentation', true),
      references: cfg.get('hover.references', true),
    },
  };
};

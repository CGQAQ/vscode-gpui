/** What a setting is as long as nobody says it. */
export function emptyValue(type) {
  switch (Array.isArray(type) ? type[0] : type) {
    case 'boolean': return false;
    case 'integer': case 'number': return 0;
    case 'string': return '';
    case 'array': return [];
    case 'object': return {};
    default: return null;
  }
}

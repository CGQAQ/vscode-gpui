// The sites that the app gets schemas from, in the form that VS Code's tests
// ask for.
const { Uri } = require('vscode');
const { matches, requestUrl } = require('../../host/builtin/json/trusted.cjs');
const { Skip } = require('./runner.js');

exports.createMatcher = async () => (address, domains) => matches(requestUrl(Uri.parse(address)), domains);
// Those tests replace every module below VS Code's own client. The app has
// another one, with the tests in host/test/json-schemas.test.mjs.
exports.createSchemaClient = async () => { throw new Skip(); };

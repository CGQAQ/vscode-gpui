// Writes the files for administrators in `docs/policies`: templates of group
// policies for Windows, a sample profile for macOS and a sample file for Linux.
// They come from the list that the app reads, `host/src/policies.json`, and a
// test compares them with it.
//   node scripts/policy-templates.mjs
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(import.meta.dirname, '..');
export const folder = join(root, 'docs', 'policies');
export const policies = JSON.parse(readFileSync(join(root, 'host/src/policies.json'), 'utf8'));
const APP = 'Code GPUI', KEY = 'CodeGPUI';
const BUNDLE = /CFBundleIdentifier<\/key>\s*<string>([^<]+)/.exec(readFileSync(join(root, 'scripts/Info.plist'), 'utf8'))[1];
// A device knows a profile by these, so they never change.
const PROFILE = 'E1F6E0A3-6E0D-4E0A-9B52-5B0B2B1C7D41', PAYLOAD = '7C9C1F0E-3B57-4C2B-8C0E-2F4D9A6E5B18';
const PAGE = 'docs/policies.md of its source code';

const xml = text => String(text).replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;');
const lines = (depth, list) => list.flat(Infinity).map(line => '\t'.repeat(depth) + line).join('\n');
const each = make => policies.map(make);
const categories = [...new Set(each(policy => policy.category))];
const string = (id, text) => `<string id="${id}">${xml(text)}</string>`;

const elements = {
  string: ({ name, choices }) => [`<enum id="${name}" valueName="${name}" required="true">`,
    choices.map(([value]) => `\t<item displayName="$(string.${name}_${value})"><value><string>${value}</string></value></item>`), '</enum>'],
  number: ({ name, minimum }) => [`<decimal id="${name}" valueName="${name}" minValue="${minimum}" required="true" />`],
  object: ({ name }) => [`<multiText id="${name}" valueName="${name}" required="true" />`],
};
const fields = {
  string: ({ name }) => `<dropdownList refId="${name}" noSort="true">${name}</dropdownList>`,
  number: ({ name, example }) => `<decimalTextBox refId="${name}" defaultValue="${example}">${name}</decimalTextBox>`,
  object: ({ name }) => `<multiTextBox refId="${name}">${name}</multiTextBox>`,
};

const admx = () => `<?xml version="1.0" encoding="utf-8"?>
<policyDefinitions xmlns="http://schemas.microsoft.com/GroupPolicy/2006/07/PolicyDefinitions" revision="1.0" schemaVersion="1.0">
	<policyNamespaces>
		<target prefix="${KEY}" namespace="${KEY}.Policies" />
	</policyNamespaces>
	<resources minRequiredRevision="1.0" />
	<supportedOn>
		<definitions>
			<definition name="Supported" displayName="$(string.Supported)" />
		</definitions>
	</supportedOn>
	<categories>
		<category displayName="$(string.Application)" name="Application" />
${lines(2, categories.map(name =>
    `<category displayName="$(string.Category_${name})" name="${name}"><parentCategory ref="Application" /></category>`))}
	</categories>
	<policies>
${lines(2, each(policy => [
    `<policy name="${policy.name}" class="Both" displayName="$(string.${policy.name})" explainText="$(string.${policy.name}_Help)" key="Software\\Policies\\${KEY}" presentation="$(presentation.${policy.name})">`,
    `\t<parentCategory ref="${policy.category}" />`, '\t<supportedOn ref="Supported" />', '\t<elements>',
    elements[policy.type](policy).flat().map(line => '\t\t' + line), '\t</elements>', '</policy>']))}
	</policies>
</policyDefinitions>
`;

const adml = () => `<?xml version="1.0" encoding="utf-8"?>
<policyDefinitionResources xmlns="http://schemas.microsoft.com/GroupPolicy/2006/07/PolicyDefinitions" revision="1.0" schemaVersion="1.0">
	<displayName>${APP}</displayName>
	<description>Settings of ${APP} that an administrator fixes</description>
	<resources>
		<stringTable>
${lines(3, [string('Application', APP), string('Supported', APP), categories.map(name => string('Category_' + name, name)),
    each(({ name, setting, description, choices = [] }) => [string(name, name),
      string(name + '_Help', `${description}\n\nThis fixes the setting ${setting}.`),
      choices.map(([value, text]) => string(`${name}_${value}`, `${value}: ${text}`))])])}
		</stringTable>
		<presentationTable>
${lines(3, each(policy => `<presentation id="${policy.name}">${fields[policy.type](policy)}</presentation>`))}
		</presentationTable>
	</resources>
</policyDefinitionResources>
`;

const plist = entries => entries.flatMap(([name, value]) =>
  [`<key>${name}</key>`, Number.isInteger(value) ? `<integer>${value}</integer>` : `<string>${xml(value)}</string>`]);
const text = value => typeof value === 'object' ? JSON.stringify(value) : value;

const profile = () => `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
	<dict>
		<key>PayloadContent</key>
		<array>
			<dict>
${lines(4, plist([['PayloadDisplayName', APP], ['PayloadIdentifier', `${BUNDLE}.${PAYLOAD}`], ['PayloadType', BUNDLE], ['PayloadUUID', PAYLOAD],
    ['PayloadVersion', 1], ...each(({ name, example }) => [name, text(example)])]))}
			</dict>
		</array>
${lines(2, plist([['PayloadDescription', `This profile manages ${APP}. For more information see ${PAGE}.`], ['PayloadDisplayName', APP],
    ['PayloadIdentifier', BUNDLE], ['PayloadType', 'Configuration'], ['PayloadUUID', PROFILE], ['PayloadVersion', 1], ['TargetDeviceType', 5]]))}
	</dict>
</plist>
`;

/** The files by their place in the folder. */
export function templates() {
  return {
    [KEY + '.admx']: admx(),
    [`en-US/${KEY}.adml`]: adml(),
    'code-gpui.mobileconfig': profile(),
    'policy.json': JSON.stringify(Object.fromEntries(each(({ name, example }) => [name, example])), null, 2) + '\n',
  };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  for (const [name, content] of Object.entries(templates())) {
    const path = join(folder, name);
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, content);
  }
}

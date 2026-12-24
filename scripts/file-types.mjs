// The kinds of files that Code GPUI offers itself for. The setup program for
// Windows gets a line for each. They only add to the list of "Open with", as
// the one of VS Code does, and never change what opens a file already.

/** What Explorer calls a file, and the ends of its name. */
export const kinds = {
  ASCX: 'ascx', ASP: 'asp', ASPX: 'aspx',
  Bash: 'bash', 'Bash Login': 'bash_login', 'Bash Logout': 'bash_logout', 'Bash Profile': 'bash_profile', 'Bash RC': 'bashrc',
  BibTeX: 'bib', 'Bower RC': 'bowerrc',
  C: 'c', 'C Header': 'h', 'C#': 'cs', 'C# Project': 'csproj', 'C# Script': 'csx',
  'C++': 'c++ cc cpp cxx', 'C++ Header': 'h++ hh hpp hxx',
  'CakePHP Template': 'ctp', Clojure: 'clj clojure', ClojureScript: 'cljs', CLJX: 'cljx', CMake: 'cmake',
  'Code Workspace': 'code-workspace', CoffeeScript: 'coffee', 'Comma Separated Values': 'csv',
  Configuration: 'cfg config', Containerfile: 'containerfile', CSHTML: 'cshtml', CSS: 'css',
  Dart: 'dart', Diff: 'diff', Dockerfile: 'dockerfile', 'Document Type Definition': 'dtd', Dot: 'dot',
  'Editor Config': 'editorconfig', 'Extensible Data Notation': 'edn',
  'F#': 'fs', 'F# Script': 'fsscript fsx', 'F# Signature': 'fsi',
  Gemspec: 'gemspec', 'Git Attributes': 'gitattributes', 'Git Config': 'gitconfig', 'Git Ignore': 'gitignore',
  Go: 'go', Gradle: 'gradle', Groovy: 'groovy', Handlebars: 'handlebars hbs', 'Hiera Eyaml': 'eyaml eyml',
  HTML: 'htm html xhtml', INI: 'ini', Jade: 'jade', Java: 'jav java', 'Java Server Pages': 'jsp',
  JavaScript: 'cjs js jsx mjs', 'JavaScript HTML Template': 'jshtm', 'JSCS RC': 'jscsrc', 'JSHint RC': 'jshintrc',
  JSON: 'json', Jupyter: 'ipynb', LaTeX: 'cls tex', LESS: 'less', Log: 'log', Lua: 'lua', Makefile: 'makefile mk',
  Markdown: 'markdown md mdown mdtext mdtxt mdwn mkd mkdn', MDoc: 'mdoc', 'NPM Ignore': 'npmignore',
  'Objective C': 'm', OCaml: 'ml mli',
  Perl: 'pl pp t', 'Perl 6': 'pl6', 'Perl 6 Module': 'pm6', 'Perl CGI': 'psgi', 'Perl Module': 'pm', 'Perl POD': 'pod',
  PHP: 'php', 'PHP HTML': 'phtml', PowerShell: 'ps1', 'PowerShell Module': 'psm1', 'PowerShell Module Manifest': 'psd1',
  Profile: 'profile', Properties: 'plist properties', Python: 'py pyi',
  R: 'r', 'R History': 'rhistory', 'R Profile': 'rprofile', 'Restructured Text': 'rst', 'Rich Text': 'rt',
  Ruby: 'erb rb', Rust: 'rs', Sass: 'sass scss', SH: 'sh', SHTML: 'shtml', SQL: 'sql', SVG: 'svg',
  Text: 'txt', TOML: 'toml', TypeScript: 'ts tsx', 'Visual Basic': 'vb', Vue: 'vue',
  WiX: 'wxs', 'WiX Include': 'wxi', 'WiX Localization': 'wxl', XAML: 'xaml', XML: 'xml', YAML: 'yaml yml', ZSH: 'zsh',
};

const quote = text => '"' + text.replaceAll('"', '""') + '"';

/**
 * Lines for the section [Registry] of windows-setup.iss, which defines Start.
 * The uninstaller goes through them from the last to the first. So it takes
 * out the value first, and then the keys that nobody else uses.
 */
export function registry() {
  const lines = [];
  const line = (key, flags, name, value) => lines.push('Root: HKCU; Subkey: ' + quote('Software\\Classes\\' + key) +
    (value === undefined ? '; ValueType: none' : `; ValueType: string; ValueName: ${quote(name)}; ValueData: ${quote(value)}`) +
    '; Tasks: associatewithfiles' + (flags && '; Flags: ' + flags));
  for (const [kind, ends] of Object.entries(kinds)) {
    for (const end of ends.split(' ')) {
      const id = 'CodeGPUI.' + end;
      line('.' + end, 'uninsdeletekeyifempty');
      line(`.${end}\\OpenWithProgids`, 'uninsdeletekeyifempty');
      line(`.${end}\\OpenWithProgids`, 'uninsdeletevalue', id, '');
      line(id, 'uninsdeletekey', '', kind + ' Source File');
      line(id, '', 'AppUserModelID', 'CodeGPUI.Editor');
      line(id + '\\DefaultIcon', '', '', '{app}\\{#Start},0');
      line(id + '\\shell\\open\\command', '', '', '"{app}\\{#Start}" "%1"');
    }
  }
  return lines.join('\r\n') + '\r\n';
}

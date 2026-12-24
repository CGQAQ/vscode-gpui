# Looks at what the setup program left for this user in Windows. It changes
# nothing. "installed" is for after an installation with every task, "removed"
# for after the uninstaller. "path" only prints the PATH of the user.
param([Parameter(Mandatory)][ValidateSet('installed', 'removed', 'path')][string]$State, [string]$Before)
$ErrorActionPreference = 'Stop'

$app = "$env:LOCALAPPDATA\Programs\Code GPUI"
$start = "`"$app\bin\code-gpui-window.exe`""
$file = "$start `"%1`""
$folder = "$start `"%V`""
# The default value of each of these keys below HKCU\Software\Classes.
$commands = [ordered]@{
  'code-gpui\shell\open\command' = "$start --open-url -- `"%1`""
  'Applications\code-gpui-window.exe\shell\open\command' = $file
  '*\shell\CodeGPUI\command' = $file
  'Directory\shell\CodeGPUI\command' = $folder
  'Directory\Background\shell\CodeGPUI\command' = $folder
  'Drive\shell\CodeGPUI\command' = $folder
  'CodeGPUI.js\shell\open\command' = $file
  'CodeGPUI.c++\shell\open\command' = $file
  'CodeGPUI.zsh\shell\open\command' = $file
}

function Read-Class([string]$Key, [string]$Name) {
  [Microsoft.Win32.Registry]::GetValue("HKEY_CURRENT_USER\Software\Classes\$Key", $Name, $null)
}

function Read-UserPath {
  $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment')
  $path = $key.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
  $key.Close()
  $path.TrimEnd(';')
}

if ($State -eq 'path') { return Read-UserPath }

$wrong = @()
$installed = $State -eq 'installed'
foreach ($key in $commands.Keys) {
  $found = Read-Class $key ''
  $expected = if ($installed) { $commands[$key] } else { $null }
  if ($found -cne $expected) { $wrong += "$key has: $found" }
}
if ($installed -ne ('' -ceq (Read-Class 'code-gpui' 'URL Protocol'))) { $wrong += 'code-gpui: URL Protocol' }
if ($installed -ne ('' -ceq (Read-Class '.js\OpenWithProgids' 'CodeGPUI.js'))) { $wrong += '.js: OpenWithProgids' }

$path = Read-UserPath
$entry = "$app\command"
if ($installed -ne (($path -split ';') -ccontains $entry)) { $wrong += "PATH is: $path" }
if ($PSBoundParameters.ContainsKey('Before')) {
  $expected = if ($installed) { "$Before;$entry".TrimStart(';') } else { $Before }
  if ($path -cne $expected) { $wrong += "PATH was: $Before" }
}
if ($installed) {
  $command = "$entry\code-gpui.cmd"
  $version = if (Test-Path -LiteralPath $command) { & $command --version }
  if ("$version" -notlike 'Code GPUI *') { $wrong += "The command said: $version" }
} else {
  $left = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Software\Classes')
  $wrong += @($left.GetSubKeyNames() | Where-Object { $_ -like 'CodeGPUI*' -or $_ -eq 'code-gpui' })
  $left.Close()
}
if ($wrong) { throw "Not as it should be when $State`: `n$($wrong -join "`n")" }
"The system is as it should be when $State."

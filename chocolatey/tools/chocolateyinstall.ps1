$ErrorActionPreference = 'Stop'

$packageArgs = @{
  packageName    = $env:ChocolateyPackageName
  fileType       = 'msi'
  url64bit       = 'https://github.com/LogBrewCo/cli/releases/download/v0.1.100/logbrew-cli-x86_64-pc-windows-msvc.msi'
  checksum64     = '23f5a5843c9c767fc4995f12fb1296fdfdbe15bbbad35c89714f50edf8cf88dc'
  checksumType64 = 'sha256'
  softwareName   = 'logbrew-cli*'
  silentArgs     = "/qn /norestart /l*v `"$($env:TEMP)\$($env:ChocolateyPackageName).$($env:ChocolateyPackageVersion).MsiInstall.log`""
  validExitCodes = @(0, 3010, 1641)
}

Install-ChocolateyPackage @packageArgs

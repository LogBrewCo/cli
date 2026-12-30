$ErrorActionPreference = 'Stop'

$packageArgs = @{
  packageName    = $env:ChocolateyPackageName
  fileType       = 'msi'
  url64bit       = 'https://github.com/LogBrewCo/cli/releases/download/v0.1.104/logbrew-cli-x86_64-pc-windows-msvc.msi'
  checksum64     = 'fdb45e04ac41e4a2dfebb168a5861896fd04869fd94c4426b17204e13910df45'
  checksumType64 = 'sha256'
  softwareName   = 'logbrew-cli*'
  silentArgs     = "/qn /norestart /l*v `"$($env:TEMP)\$($env:ChocolateyPackageName).$($env:ChocolateyPackageVersion).MsiInstall.log`""
  validExitCodes = @(0, 3010, 1641)
}

Install-ChocolateyPackage @packageArgs

$ErrorActionPreference = 'Stop'

$packageArgs = @{
  packageName    = $env:ChocolateyPackageName
  fileType       = 'msi'
  url64bit       = 'https://github.com/LogBrewCo/cli/releases/download/v0.1.97/logbrew-cli-x86_64-pc-windows-msvc.msi'
  checksum64     = 'd6e795dc7e003f0c4aea308b4e3d0ae41dda332fb7bf6295e2e3704adbeb1506'
  checksumType64 = 'sha256'
  softwareName   = 'logbrew-cli*'
  silentArgs     = "/qn /norestart /l*v `"$($env:TEMP)\$($env:ChocolateyPackageName).$($env:ChocolateyPackageVersion).MsiInstall.log`""
  validExitCodes = @(0, 3010, 1641)
}

Install-ChocolateyPackage @packageArgs

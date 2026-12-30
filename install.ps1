# Installs the newest Ferrite binary for Windows from GitHub Releases, verifies its SHA-256 checksum,
# and adds it to your user PATH:
#   irm https://raw.githubusercontent.com/1-7x2/ferrite/main/install.ps1 | iex
# Run it again any time to update. macOS and Linux: install.sh. Plain ASCII only.
& {
  $ErrorActionPreference = 'Stop'
  $ProgressPreference = 'SilentlyContinue'
  $from = if ($env:FERRITE_INSTALL_FROM) { $env:FERRITE_INSTALL_FROM } else { 'https://github.com/1-7x2/ferrite/releases/latest/download' }
  $installDir = if ($env:FERRITE_INSTALL_DIR) { $env:FERRITE_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA 'Ferrite\bin' }
  $temp = [IO.Path]::GetTempPath()
  $dir = ''
  try {
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    $sums = (Invoke-WebRequest "$from/SHA256SUMS" -UseBasicParsing).Content
    if ($sums -is [byte[]]) { $sums = [Text.Encoding]::UTF8.GetString($sums) }
    $hit = [regex]::Match($sums, '(?m)^([0-9a-fA-F]{64}) [ *](ferrite-(\d+(?:\.\d+)+)-windows-x64\.exe)\r?$')
    if (-not $hit.Success) { throw 'the latest release has no Windows x64 binary' }
    $sum = $hit.Groups[1].Value.ToLowerInvariant()
    $name = $hit.Groups[2].Value
    $version = $hit.Groups[3].Value

    $dir = Join-Path $temp ('ferrite-install-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
    $null = New-Item -ItemType Directory -Path $dir
    $file = Join-Path $dir $name
    $url = "$from/$name"

    Write-Host "Downloading Ferrite $version..."
    $curl = Join-Path $env:SystemRoot 'System32\curl.exe'
    if (Test-Path -LiteralPath $curl) {
      & $curl -fL --retry 3 --progress-bar -o $file $url
      if ($LASTEXITCODE -ne 0) { throw "download failed (curl $LASTEXITCODE)" }
    } else {
      Invoke-WebRequest $url -OutFile $file -UseBasicParsing
    }

    $actual = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actual -ne $sum) { throw 'download is damaged: SHA-256 checksum mismatch' }

    $null = New-Item -ItemType Directory -Force -Path $installDir
    $dest = Join-Path $installDir 'ferrite.exe'
    Copy-Item -LiteralPath $file -Destination $dest -Force

    if (-not $env:FERRITE_NO_PATH_MODIFY) {
      $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
      if (-not $userPath) { $userPath = '' }
      $parts = $userPath -split ';' | Where-Object { $_ -ne '' }
      if ($parts -notcontains $installDir) {
        $nextPath = ($parts + $installDir) -join ';'
        [Environment]::SetEnvironmentVariable('Path', $nextPath, 'User')
        $env:Path = "$installDir;$env:Path"
        Write-Host "Added $installDir to your user PATH (open a new terminal if 'ferrite' is not found)."
      }
    }

    Write-Host "Installed Ferrite $version to $dest"
    & $dest --version
    if (-not (Get-Command rustc -ErrorAction SilentlyContinue)) {
      Write-Host "Note: install Rust (https://rustup.rs) so 'ferrite run' and 'ferrite test' can compile native binaries." -ForegroundColor Yellow
    }
  } catch {
    Write-Host "Ferrite was not installed: $($_.Exception.Message)." -ForegroundColor Red
    Write-Host 'Download manually from: https://github.com/1-7x2/ferrite/releases/latest'
  } finally {
    if ($dir) { Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction SilentlyContinue }
  }
}

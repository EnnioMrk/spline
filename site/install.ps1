# Spline installer for Windows.
# Usage: irm https://spline.ennio.vip/install.ps1 | iex
#        iex "& { $(irm https://spline.ennio.vip/install.ps1) } -Uninstall"
[CmdletBinding()]
param(
  [switch]$Uninstall
)

$ErrorActionPreference = 'Stop'

$DownloadUrl = if ($env:SPLINE_DOWNLOAD_URL) { $env:SPLINE_DOWNLOAD_URL } else { 'https://spline.ennio.vip/download/spline.zip' }
$SpicetifyInstallUrl = 'https://raw.githubusercontent.com/spicetify/cli/main/install.ps1'
$ThemeName = 'spline'
$ExtName = 'spline.js'
$TempDir = $null

function Say([string]$Message) {
  Write-Host $Message
}

function Fail([string]$Message) {
  [Console]::Error.WriteLine($Message)
  exit 1
}

function Resolve-Spicetify {
  if ($env:LOCALAPPDATA) {
    $local = Join-Path $env:LOCALAPPDATA 'spicetify\spicetify.exe'
    if (Test-Path -LiteralPath $local -PathType Leaf) { return $local }
  }
  $command = Get-Command spicetify -ErrorAction SilentlyContinue | Select-Object -First 1
  if ($command) { return $command.Source }
  return $null
}

function Add-SpicetifyToPath {
  if (-not $env:LOCALAPPDATA) { return }
  $dir = Join-Path $env:LOCALAPPDATA 'spicetify'
  if (($env:PATH -split ';') -notcontains $dir) {
    $env:PATH = "$env:PATH;$dir"
  }
}

function Install-SpicetifyCli {
  Say 'Spicetify CLI was not found. Installing Spicetify...'
  $scriptPath = $null
  try {
    $scriptPath = Join-Path ([System.IO.Path]::GetTempPath()) ("spicetify-install-" + [Guid]::NewGuid().ToString('N') + ".ps1")
    Invoke-WebRequest -UseBasicParsing -Uri $SpicetifyInstallUrl -OutFile $scriptPath
    $psCommand = Get-Command powershell.exe -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $psCommand) { $psCommand = Get-Command pwsh -ErrorAction SilentlyContinue | Select-Object -First 1 }
    if ($psCommand) {
      # The official installer asks interactive questions. NonInteractive mode stops
      # those prompts; we verify the binary below and continue when it was installed.
      & $psCommand.Source -NoProfile -NonInteractive -ExecutionPolicy Bypass -File $scriptPath
    } else {
      & $scriptPath
    }
  } catch {
    Say ("Warning: the Spicetify installer reported an error: " + $_.Exception.Message)
  } finally {
    if ($scriptPath -and (Test-Path -LiteralPath $scriptPath)) {
      Remove-Item -LiteralPath $scriptPath -Force -ErrorAction SilentlyContinue
    }
  }
  $resolved = Resolve-Spicetify
  if (-not $resolved) {
    Fail "Spicetify CLI installation failed. Install it manually, then run this installer again: iwr -useb $SpicetifyInstallUrl | iex"
  }
  Add-SpicetifyToPath
  Say "Spicetify CLI is ready: $resolved"
}

$Spicetify = Resolve-Spicetify
if (-not $Uninstall) {
  if (-not $Spicetify) {
    Install-SpicetifyCli
    $Spicetify = Resolve-Spicetify
  }
  if (-not $Spicetify) {
    Fail "Spicetify CLI is not available. Install it manually, then run this installer again: iwr -useb $SpicetifyInstallUrl | iex"
  }
} else {
  if (-not $Spicetify) {
    Say 'Warning: Spicetify CLI was not found. Files will be removed, but config entries cannot be updated.'
  }
}

$AppDataDir = if ($env:APPDATA) { $env:APPDATA } else { Join-Path $HOME 'AppData\Roaming' }

function Get-SpicetifyConfigDir([string]$SpicetifyPath) {
  if ($env:SPICETIFY_CONFIG_DIR) { return $env:SPICETIFY_CONFIG_DIR }
  # Use -c (config file path). "spicetify config-dir" opens File Explorer.
  if ($SpicetifyPath) {
    $output = & $SpicetifyPath -c 2>$null
    $exitCode = $LASTEXITCODE
    if ($exitCode -eq 0 -and $output) {
      $lines = @($output | ForEach-Object { "$_".Trim() } | Where-Object { $_ -ne '' })
      if ($lines.Count -gt 0) {
        $configFile = $lines[-1]
        $parent = Split-Path -Parent $configFile
        if ($parent) { return $parent }
      }
    }
  }
  return (Join-Path $AppDataDir 'spicetify')
}

function Disable-SpotifyAutoUpdates([string]$SpicetifyPath) {
  Say 'Disabling Spotify automatic updates...'
  try {
    & $SpicetifyPath spotify-updates block
    if ($LASTEXITCODE -ne 0) {
      Say 'Warning: could not disable Spotify automatic updates automatically.'
      Say 'Retry with: spicetify spotify-updates block'
    }
  } catch {
    Say ("Warning: could not disable Spotify automatic updates: " + $_.Exception.Message)
    Say 'Retry with: spicetify spotify-updates block'
  }
}

function Test-HasBackup([string[]]$Paths) {
  foreach ($path in $Paths) {
    if (Test-Path -LiteralPath $path -PathType Container) {
      $found = Get-ChildItem -LiteralPath $path -Filter '*.spa' -File -ErrorAction SilentlyContinue | Select-Object -First 1
      if ($found) { return $true }
    }
  }
  return $false
}

function Stop-Spotify {
  $procs = @(Get-Process -Name Spotify -ErrorAction SilentlyContinue)
  if ($procs.Count -eq 0) { return }
  Say 'Closing Spotify...'
  foreach ($p in $procs) {
    try { $p.CloseMainWindow() | Out-Null } catch {}
  }
  $deadline = (Get-Date).AddSeconds(6)
  while ((Get-Date) -lt $deadline) {
    $left = @(Get-Process -Name Spotify -ErrorAction SilentlyContinue)
    if ($left.Count -eq 0) { return }
    Start-Sleep -Milliseconds 250
  }
  Get-Process -Name Spotify -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  Start-Sleep -Milliseconds 600
}

$ConfigDir = Get-SpicetifyConfigDir $Spicetify
if (-not $ConfigDir) {
  Fail 'Could not find the Spicetify config folder. Set SPICETIFY_CONFIG_DIR.'
}

$ThemesDir = Join-Path $ConfigDir 'Themes'
$ThemeDir = Join-Path $ThemesDir $ThemeName
$ExtensionsDir = Join-Path $ConfigDir 'Extensions'
$ExtensionFile = Join-Path $ExtensionsDir $ExtName

if ($Uninstall) {
  if (Test-Path -LiteralPath $ThemeDir) {
    Remove-Item -LiteralPath $ThemeDir -Recurse -Force
  }
  if (Test-Path -LiteralPath $ExtensionFile) {
    Remove-Item -LiteralPath $ExtensionFile -Force
  }
  Say "Removed theme: $ThemeDir"
  Say "Removed extension: $ExtensionFile"

  if ($Spicetify) {
    & $Spicetify config extensions "$ExtName-"
    if ($LASTEXITCODE -ne 0) {
      Say 'Warning: could not update the Spicetify extensions list.'
      Say "Run: spicetify config extensions $ExtName-"
    }
    $currentOutput = & $Spicetify config current_theme 2>$null
    $currentExit = $LASTEXITCODE
    if ($currentExit -eq 0 -and $currentOutput) {
      $currentTheme = @($currentOutput)[-1].ToString().Trim()
      if ($currentTheme -eq $ThemeName) {
        & $Spicetify config current_theme default
        if ($LASTEXITCODE -ne 0) {
          Say 'Warning: could not reset current_theme. Run: spicetify config current_theme default'
        }
      }
    }
  } else {
    Say 'Skipped Spicetify config updates because the Spicetify CLI is not available.'
  }

  Say 'Spline is uninstalled.'
  Say 'Spotify automatic updates were left unchanged by this uninstall.'
  Say "Run 'spicetify restore backup apply' with Spotify closed to restore the previous look."
  exit 0
}

try {
  $TempDir = Join-Path ([System.IO.Path]::GetTempPath()) ("spline-" + [Guid]::NewGuid().ToString('N'))
  New-Item -ItemType Directory -Path $TempDir -Force | Out-Null
  $ZipFile = Join-Path $TempDir 'spline.zip'
  $ExtractDir = Join-Path $TempDir 'extracted'

  Say 'Downloading spline.zip...'
  Invoke-WebRequest -UseBasicParsing -Uri $DownloadUrl -OutFile $ZipFile
  Expand-Archive -LiteralPath $ZipFile -DestinationPath $ExtractDir -Force

  $ExtractThemeDir = Join-Path $ExtractDir 'theme'
  $ExtractThemeColor = Join-Path $ExtractThemeDir 'color.ini'
  $ExtractThemeCss = Join-Path $ExtractThemeDir 'user.css'
  $ExtractExtDir = Join-Path $ExtractDir 'extensions'
  $ExtractExtFile = Join-Path $ExtractExtDir $ExtName

  if (-not (Test-Path -LiteralPath $ExtractThemeColor -PathType Leaf)) { Fail 'The archive is missing theme/color.ini.' }
  if (-not (Test-Path -LiteralPath $ExtractThemeCss -PathType Leaf)) { Fail 'The archive is missing theme/user.css.' }
  if (-not (Test-Path -LiteralPath $ExtractExtFile -PathType Leaf)) { Fail "The archive is missing extensions/$ExtName." }

  New-Item -ItemType Directory -Path $ThemesDir -Force | Out-Null
  New-Item -ItemType Directory -Path $ExtensionsDir -Force | Out-Null
  if (Test-Path -LiteralPath $ThemeDir) {
    Remove-Item -LiteralPath $ThemeDir -Recurse -Force
  }
  New-Item -ItemType Directory -Path $ThemeDir -Force | Out-Null
  Copy-Item -LiteralPath $ExtractThemeColor -Destination (Join-Path $ThemeDir 'color.ini') -Force
  Copy-Item -LiteralPath $ExtractThemeCss -Destination (Join-Path $ThemeDir 'user.css') -Force
  Copy-Item -LiteralPath $ExtractExtFile -Destination $ExtensionFile -Force
  Say "Installed theme: $ThemeDir"
  Say "Installed extension: $ExtensionFile"

  Stop-Spotify
  Disable-SpotifyAutoUpdates $Spicetify

  $BackupPaths = @()
  if ($env:SPICETIFY_STATE) {
    $BackupPaths += (Join-Path $env:SPICETIFY_STATE 'Backup')
  }
  $BackupPaths += (Join-Path (Join-Path $AppDataDir 'spicetify') 'Backup')
  $BackupPaths += (Join-Path $ConfigDir 'Backup')

  if (-not (Test-HasBackup $BackupPaths)) {
    Say 'Creating the Spicetify backup...'
    & $Spicetify backup
    if ($LASTEXITCODE -ne 0) {
      Fail 'spicetify backup failed. Close Spotify and run: spicetify backup apply'
    }
  }

  Say 'Selecting Spline...'
  & $Spicetify config current_theme $ThemeName
  if ($LASTEXITCODE -ne 0) { Fail 'spicetify config current_theme failed.' }
  & $Spicetify config color_scheme Base
  if ($LASTEXITCODE -ne 0) { Fail 'spicetify config color_scheme failed.' }
  & $Spicetify config extensions $ExtName
  if ($LASTEXITCODE -ne 0) { Fail 'spicetify config extensions failed.' }

  Say 'Applying Spline...'
  & $Spicetify apply
  if ($LASTEXITCODE -ne 0) {
    [Console]::Error.WriteLine('spicetify apply failed. Close Spotify, then run:')
    [Console]::Error.WriteLine('  spicetify apply')
    [Console]::Error.WriteLine('If Spotify was updated recently, run:')
    [Console]::Error.WriteLine('  spicetify restore backup apply')
    exit 1
  }

  Say 'Done. Spotify is ready.'
}
finally {
  if ($TempDir -and (Test-Path -LiteralPath $TempDir)) {
    Remove-Item -LiteralPath $TempDir -Recurse -Force -ErrorAction SilentlyContinue
  }
}

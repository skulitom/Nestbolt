# Install the nestbolt command and the nestbolt-mcp server from a GitHub release:
#   irm https://raw.githubusercontent.com/skulitom/Nestbolt/main/scripts/install.ps1 | iex
# $env:NESTBOLT_VERSION = '0.4.0' picks a release, $env:NESTBOLT_INSTALL_DIR another folder.
# Works in Windows PowerShell 5.1 and PowerShell 7. It throws instead of exiting, because
# under iex an exit would close the user's window.
function Install-Nestbolt {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

    $releases = if ($env:NESTBOLT_RELEASES) { $env:NESTBOLT_RELEASES } else { 'https://github.com/skulitom/Nestbolt/releases' }
    $dir = if ($env:NESTBOLT_INSTALL_DIR) { $env:NESTBOLT_INSTALL_DIR } else { Join-Path $HOME '.local\bin' }
    if (-not [Environment]::Is64BitOperatingSystem) { throw 'Nestbolt needs 64-bit Windows.' }
    $target = 'x86_64-pc-windows-msvc'

    $tmp = Join-Path ([IO.Path]::GetTempPath()) ('nestbolt-' + [guid]::NewGuid())
    New-Item -ItemType Directory $tmp | Out-Null
    try {
        $sums = Join-Path $tmp 'sums'
        $from = if ($env:NESTBOLT_VERSION) { 'download/v' + $env:NESTBOLT_VERSION.TrimStart('v') } else { 'latest/download' }
        Invoke-WebRequest -UseBasicParsing "$releases/$from/SHA256SUMS" -OutFile $sums
        # The checksum file also says which version this is.
        $line = Get-Content $sums | Where-Object { $_ -match "^([0-9a-f]{64}) [ *](nestbolt-v([0-9A-Za-z.-]+)-$target\.zip)$" } | Select-Object -First 1
        if (-not $line) { throw "That release has no build for $target." }
        $null = $line -match '^([0-9a-f]{64}) [ *](nestbolt-v([0-9A-Za-z.-]+)-x86_64-pc-windows-msvc\.zip)$'
        $want, $file, $version = $Matches[1], $Matches[2], $Matches[3]

        Write-Host "Downloading Nestbolt $version for $target"
        $archive = Join-Path $tmp 'archive.zip'
        Invoke-WebRequest -UseBasicParsing "$releases/download/v$version/$file" -OutFile $archive
        # .NET instead of Get-FileHash and Expand-Archive: Windows PowerShell started from
        # PowerShell 7 looks for those in the wrong module folder and does not find them.
        $sha = [Security.Cryptography.SHA256]::Create()
        $got = [BitConverter]::ToString($sha.ComputeHash([IO.File]::ReadAllBytes($archive))) -replace '-'
        if ($got -ne $want) {
            throw 'The download does not match its checksum; nothing was installed.'
        }
        $files = Join-Path $tmp 'files'
        [void][Reflection.Assembly]::LoadWithPartialName('System.IO.Compression.FileSystem')
        [IO.Compression.ZipFile]::ExtractToDirectory($archive, $files)
        $names = 'nestbolt.exe', 'nestbolt-mcp.exe'
        foreach ($name in $names) {
            if (-not (Test-Path (Join-Path $files $name))) { throw 'The archive is incomplete; nothing was installed.' }
        }
        & (Join-Path $files 'nestbolt.exe') --version | Out-Null
        if ($LASTEXITCODE -ne 0) { throw 'The program does not run on this system; nothing was installed.' }

        New-Item -ItemType Directory -Force $dir | Out-Null
        $dir = (Resolve-Path $dir).ProviderPath
        # Copied beside the old programs first, so that only renames are left to go wrong.
        $id = [guid]::NewGuid().ToString('N')
        try {
            foreach ($name in $names) { Copy-Item (Join-Path $files $name) (Join-Path $dir "$name.$id.new") }
            foreach ($name in $names) {
                $path = Join-Path $dir $name
                # Windows can't overwrite a server that is running, but it can rename it.
                $old = Test-Path $path
                if ($old) { Move-Item $path "$path.$id.old" }
                try {
                    Move-Item "$path.$id.new" $path
                } catch {
                    if ($old) { Move-Item "$path.$id.old" $path }
                    throw
                }
            }
        } finally {
            foreach ($name in $names) {
                Remove-Item (Join-Path $dir "$name.$id.new") -Force -ErrorAction SilentlyContinue
                # A copy that is still running stays until the next install.
                if (Test-Path (Join-Path $dir $name)) {
                    Get-ChildItem $dir -Filter "$name.*.old" | Remove-Item -Force -ErrorAction SilentlyContinue
                }
            }
        }
    } finally {
        Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
    }

    Write-Host "Installed nestbolt and nestbolt-mcp $version in $dir"
    if (($env:PATH -split ';').TrimEnd('\') -notcontains $dir.TrimEnd('\')) {
        Write-Host 'That folder is not on your PATH. To add it, search the Start menu for "environment variables for your account",'
        Write-Host "edit Path, add this folder, and open a new terminal: $dir"
    }
    Write-Host 'For Claude Code, use either the Nestbolt plugin (it needs the PATH) or:'
    Write-Host "  claude mcp add --scope user nestbolt -- `"$dir\nestbolt-mcp.exe`""
}

Install-Nestbolt

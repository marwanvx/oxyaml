$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

try {
    $installed = Get-Command oxyaml -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($installed) {
        $binary = $installed.Source
    } else {
        $nativeArch = $env:PROCESSOR_ARCHITEW6432
        if (!$nativeArch) { $nativeArch = $env:PROCESSOR_ARCHITECTURE }
        $arch = switch ($nativeArch) {
            'AMD64' { 'x86_64' }
            'ARM64' { 'aarch64' }
            default { throw "Unsupported Windows architecture: $_" }
        }
        $version = (Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot '.claude-plugin/plugin.json') | ConvertFrom-Json).version
        if ($version -cnotmatch '^[0-9][0-9A-Za-z.+-]*$') {
            throw "Invalid plugin version: $version"
        }

        $cache = $env:CLAUDE_PLUGIN_DATA
        if (!$cache) { $cache = Join-Path $env:LOCALAPPDATA 'oxyaml-claude' }
        $target = "$arch-pc-windows-msvc"
        $installDir = Join-Path $cache "oxyaml/v$version/$target"
        $binary = Join-Path $installDir 'oxyaml.exe'
        if (!(Get-Item -LiteralPath $binary -ErrorAction SilentlyContinue).Length) {
            $stage = Join-Path $installDir ('.download.' + [Guid]::NewGuid())
            [void][IO.Directory]::CreateDirectory($stage)
            try {
                $stem = "oxyaml-$target"
                $asset = "$stem.zip"
                $archive = Join-Path $stage $asset
                $checksum = Join-Path $stage 'checksum'
                $baseUrl = $env:OXYAML_RELEASE_BASE_URL
                if (!$baseUrl) { $baseUrl = 'https://github.com/marwanvx/oxyaml/releases/download' }
                $url = "$($baseUrl.TrimEnd('/'))/v$version/$asset"

                Invoke-WebRequest -UseBasicParsing -Uri "$url.sha256" -OutFile $checksum -TimeoutSec 60
                Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $archive -TimeoutSec 60
                $expected = ((Get-Content -Raw -LiteralPath $checksum).Trim() -split '\s+')[0]
                if ($expected -notmatch '^[0-9a-f]{64}$') {
                    throw "Invalid SHA-256 checksum for $asset"
                }
                if ([BitConverter]::ToString([Security.Cryptography.SHA256]::Create().ComputeHash([IO.File]::ReadAllBytes($archive))).Replace('-', '') -ne $expected) {
                    throw "SHA-256 checksum mismatch for $asset"
                }

                Add-Type -AssemblyName System.IO.Compression.FileSystem
                $zip = [IO.Compression.ZipFile]::OpenRead($archive)
                $stagedBinary = Join-Path $stage 'oxyaml.exe'
                try {
                    $entry = $zip.GetEntry('oxyaml.exe')
                    if (!$entry) { $entry = $zip.GetEntry("$stem/oxyaml.exe") }
                    if (!$entry) { $entry = $zip.GetEntry("./$stem/oxyaml.exe") }
                    if (!$entry -or !$entry.Length) { throw "$asset does not contain a usable oxyaml.exe" }
                    [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $stagedBinary)
                } finally {
                    $zip.Dispose()
                }

                try {
                    if ([IO.File]::Exists($binary)) {
                        [IO.File]::Replace($stagedBinary, $binary, $null)
                    } else {
                        [IO.File]::Move($stagedBinary, $binary)
                    }
                } catch [IO.IOException] {
                    # Another Claude session may have installed the same version.
                    if (!(Get-Item -LiteralPath $binary -ErrorAction SilentlyContinue).Length) { throw }
                }
            } finally {
                Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
            }
        }
    }

    # Pass the original pipes through so PowerShell cannot rewrite LSP frames.
    $startInfo = New-Object System.Diagnostics.ProcessStartInfo
    $startInfo.FileName = $binary
    $startInfo.Arguments = '--stdio'
    $startInfo.WorkingDirectory = (Get-Location).ProviderPath
    $startInfo.UseShellExecute = $false
    if ([IO.Path]::GetExtension($binary) -in '.cmd', '.bat') {
        $startInfo.FileName = Join-Path $env:SystemRoot 'System32/cmd.exe'
        $startInfo.EnvironmentVariables['OXYAML_LSP_BINARY'] = $binary
        $startInfo.Arguments = '/d /s /v:off /c ""%OXYAML_LSP_BINARY%" --stdio"'
    }
    $process = [Diagnostics.Process]::Start($startInfo)
    $process.WaitForExit()
    exit $process.ExitCode
} catch {
    [Console]::Error.WriteLine("oxyaml-lsp: $_")
    exit 1
}

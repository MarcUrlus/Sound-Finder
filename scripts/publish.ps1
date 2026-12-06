<#
.SYNOPSIS
Publishes SoundFinder on GitHub as a PUBLIC repository with a Release asset.

.REQUIREMENTS
  1. GitHub CLI installed:  winget install --id GitHub.cli
  2. Authenticated once:    gh auth login   (choose GitHub.com -> HTTPS -> browser)
     The token needs: repo/Contents write, Administration write (to make the repo public),
     and Metadata read. A fine-grained PAT with Contents + Administration + Metadata works too.

.EXAMPLE
  .\scripts\publish.ps1 -GitHubUser marc-urlus -CoffeeUser marcurlus
#>

param(
    [Parameter(Mandatory = $true)]
    [string]$GitHubUser,

    [string]$RepoName = 'Sound-Finder',

    # Your Buy Me a Coffee / Ko-fi handle.
    [string]$CoffeeUser = 'marcurlus',

    [string]$Tag = 'v0.10.1',

    [string]$ReleaseZip = 'SoundFinder_V0.10.1_Windows64.zip'
)

# Native commands write to stderr for normal messages; keep PowerShell from
# turning that into terminating errors. Failures are checked via $LASTEXITCODE.
$ErrorActionPreference = 'Continue'

$RepoRoot = (Resolve-Path (Split-Path -Parent $PSScriptRoot)).Path
$SafePath = $RepoRoot.Replace('\', '/')

function Invoke-Git {
    param([string[]]$Arguments)
    & git -C $SafePath -c "safe.directory=$SafePath" -c core.logAllRefUpdates=false @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "git command failed: git $($Arguments -join ' ')"
    }
}

# --- 1. Check GitHub CLI and authentication -----------------------------------
if (-not (Get-Command gh -ErrorAction SilentlyContinue)) {
    throw "GitHub CLI not found. Install it with: winget install --id GitHub.cli"
}

& gh auth status 2>$null | Out-Null
if ($LASTEXITCODE -ne 0) {
    throw "Not authenticated. Run 'gh auth login' first (browser login, HTTPS)."
}

$Login = (& gh api user --jq .login).Trim()
$AuthorName = 'Marc Urlus'
$AuthorEmail = "$Login@users.noreply.github.com"

# --- 2. Replace the documentation placeholders --------------------------------
$DocFiles = @(
    (Join-Path $RepoRoot 'README.md'),
    (Join-Path $RepoRoot '.github/FUNDING.yml')
)
$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)

foreach ($File in $DocFiles) {
    $Original = [System.IO.File]::ReadAllText($File)
    $Updated = $Original.Replace('VOTRE_PSEUDO', $GitHubUser)
    if ($CoffeeUser) {
        $Updated = $Updated.Replace('VOTRE_COFFEE', $CoffeeUser)
    }
    # Only write when a placeholder was really present (the docs are already filled in).
    if ($Updated -ne $Original) {
        [System.IO.File]::WriteAllText($File, $Updated, $Utf8NoBom)
    }
}

if (-not $CoffeeUser) {
    Write-Warning "No -CoffeeUser given: the Buy Me a Coffee link still contains VOTRE_COFFEE."
}
if ((Select-String -Path (Join-Path $RepoRoot '.github/FUNDING.yml') -Pattern 'VOTRE_COFFEE' -Quiet)) {
    Write-Warning "FUNDING.yml still has a placeholder. The Sponsor button will be inactive until it is replaced."
}

# --- 3. Commit and push --------------------------------------------------------
Invoke-Git @('add', '-A')
$Pending = & git -C $SafePath -c "safe.directory=$SafePath" -c core.logAllRefUpdates=false status --porcelain
if ($Pending) {
    Invoke-Git @('-c', "user.name=$AuthorName", '-c', "user.email=$AuthorEmail", 'commit', '-m', 'Prepare public GitHub release v0.10.1')
}
Invoke-Git @('branch', '-M', 'main')

$FullName = "$GitHubUser/$RepoName"

& gh repo view $FullName 2>$null | Out-Null
if ($LASTEXITCODE -ne 0) {
    & gh repo create $FullName --public --confirm
    if ($LASTEXITCODE -ne 0) { throw "Could not create GitHub repository $FullName" }
}

$RemoteUrl = "https://github.com/$FullName.git"
$Remotes = & git -C $SafePath -c "safe.directory=$SafePath" -c core.logAllRefUpdates=false remote
if ($Remotes -notcontains 'origin') {
    Invoke-Git @('remote', 'add', 'origin', $RemoteUrl)
} else {
    Invoke-Git @('remote', 'set-url', 'origin', $RemoteUrl)
}
Invoke-Git @('push', '-u', 'origin', 'main')

# --- 4. Repository settings: public, searchable, described --------------------
$Description = 'Fast local sound library browser with waveforms, favorites, excerpt drag-and-drop to DAWs and optional SoundCraft export.'
& gh repo edit $FullName `
    --description $Description `
    --add-topic rust --add-topic egui --add-topic audio --add-topic sound-library `
    --add-topic davinci-resolve --add-topic fairlight --add-topic soundcraft --add-topic windows `
    --visibility public --accept-visibility-change-consequences 2>$null | Out-Null
if ($LASTEXITCODE -ne 0) {
    Write-Warning "Repository was created and pushed, but applying description/topics/visibility failed. Check it manually in GitHub Settings."
}

# --- 5. Create or update the public Release ------------------------------------
$ZipPath = Join-Path $RepoRoot $ReleaseZip
if (-not (Test-Path $ZipPath)) {
    throw "Release archive not found: $ZipPath"
}

$NotesPath = Join-Path $env:TEMP 'soundfinder_release_notes.md'
$Notes = @"
SoundFinder $Tag - Windows 64-bit

Highlights:
- Fast recursive import with parallel decoding and metadata cache.
- Waveform playback, In/Out points, WAV excerpt saving.
- Drag a whole file or just an excerpt into Resolve/Fairlight, Reaper or SoundCraft.
- Favorites window with clickable paths, copy links and drag-out.
- Folder grouping with collapsible headers and keyboard navigation (arrows, +/-3s jumps).
- Optional incremental export to an existing SoundCraft project.

No installation, no Python, no administrator rights. Unzip and run SoundFinder.exe.
Licensed under MIT. See README.md and LICENSE in the repository.
"@
[System.IO.File]::WriteAllText($NotesPath, $Notes, $Utf8NoBom)

& gh release view $Tag --repo $FullName 2>$null | Out-Null
if ($LASTEXITCODE -ne 0) {
    & gh release create $Tag $ZipPath --repo $FullName --title "SoundFinder $Tag" --notes-file $NotesPath
    if ($LASTEXITCODE -ne 0) { throw "Could not create GitHub Release $Tag" }
} else {
    & gh release upload $Tag $ZipPath --repo $FullName --clobber
    if ($LASTEXITCODE -ne 0) { throw "Could not upload release asset $ReleaseZip" }
}

Write-Host ""
Write-Host "Done."
Write-Host "Public repository : https://github.com/$FullName"
Write-Host "Download page     : https://github.com/$FullName/releases"
Write-Host "Direct download   : https://github.com/$FullName/releases/download/$Tag/$ReleaseZip"

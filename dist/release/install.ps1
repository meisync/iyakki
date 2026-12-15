# IYAKKI installer for Windows (PowerShell 5.1 or 7): downloads the image of your platform from the release, checks it, and calls
# iyakki-usbwrite.exe to write it to a disk. It mirrors install.sh (F-SDK-9952); read that file's header for the rules, they are the same.
#
#   powershell -ExecutionPolicy Bypass -File install.ps1 [-NoVerify] PLATFORM [VERSION]      PLATFORM is x86_64, pi5 or kv260
#
# In order: downloads SHA256SUMS and SHA256SUMS.sig; checks the signature BY DEFAULT with the release public key carried in this script (an
# Ed25519 check written in this file, no other tool needed; -NoVerify skips it, loudly); downloads the image (or its parts) and checks every
# sum; joins the parts; runs `iyakki-usbwrite.exe list` and shows it; asks YOU to type the disk name; runs `iyakki-usbwrite.exe write IMAGE DISK`,
# which asks you again to type the disk name and has no yes flag. This script never skips that question and never passes a disk it was not
# given by you. It erases the disk you name. Run it as an administrator (the writer needs it to open the disk).
#
# Settings (environment), as in install.sh:
#   IYAKKI_RELEASE_BASE  where the release folders are (BASE/vVERSION/FILE)
#   IYAKKI_PUBKEY        file with the 64-hex public key of the release signature (lines starting with # ignored); overrides DefaultPubKey
#   IYAKKI_NO_VERIFY     1 = the same as -NoVerify
#   IYAKKI_WORKDIR       where files are downloaded (default .\iyakki-download-VERSION)
#   IYAKKI_USBWRITE      path of iyakki-usbwrite.exe (default: the one on PATH, else downloaded from the release)
#   IYAKKI_PS_LIBONLY    1 = only define the functions (the tests use it)
param(
    [switch]$NoVerify,
    [Parameter(Position = 0)][string]$Platform = "",
    [Parameter(Position = 1)][string]$Version = ""
)
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
$ReleaseBase = if ($env:IYAKKI_RELEASE_BASE) { $env:IYAKKI_RELEASE_BASE } else { "https://github.com/meisync/iyakki/releases/download" }
$DefaultVersion = "@VERSION@"
# The public key (64 hex characters) that signs SHA256SUMS of every release; the same as DEFAULT_PUBKEY in install.sh and legal/downloads-manifest.pub (a test keeps them the same).
$DefaultPubKey = "5eb1dfe1d8eeb40b2b1aace60ce6272700b391c8a942ab13c47f12c506c2972d"

function Stop-Install([string]$Message) {
    [Console]::Error.WriteLine("install.ps1: $Message")
    exit 1
}

# ---- Ed25519 verification (RFC 8032, section 5.1.7) with System.Numerics.BigInteger; SHA-512 from .NET -------------------------------
Add-Type -AssemblyName System.Numerics
$script:P = [System.Numerics.BigInteger]::Pow(2, 255) - 19
$script:L = [System.Numerics.BigInteger]::Pow(2, 252) + [System.Numerics.BigInteger]::Parse("27742317777372353535851937790883648493")
function Mod-Pos([System.Numerics.BigInteger]$a, [System.Numerics.BigInteger]$m) { $r = [System.Numerics.BigInteger]::Remainder($a, $m); if ($r.Sign -lt 0) { $r += $m }; return $r }
function Inv-P([System.Numerics.BigInteger]$a) { return [System.Numerics.BigInteger]::ModPow((Mod-Pos $a $script:P), $script:P - 2, $script:P) }
$script:D = Mod-Pos ((-121665) * (Inv-P 121666)) $script:P
$script:SqrtM1 = [System.Numerics.BigInteger]::ModPow(2, ($script:P - 1) / 4, $script:P)
function Read-LittleEndian([byte[]]$bytes) {
    $b = New-Object byte[] ($bytes.Length + 1)
    [Array]::Copy($bytes, $b, $bytes.Length)
    return New-Object System.Numerics.BigInteger (, $b)
}
# a point is @(X, Y, Z, T) in extended coordinates; $null means "not a point"
function Recover-Point([System.Numerics.BigInteger]$y, [int]$sign) {
    $y2 = Mod-Pos ($y * $y) $script:P
    $x2 = Mod-Pos (($y2 - 1) * (Inv-P ($script:D * $y2 + 1))) $script:P
    if ($x2.IsZero) { if ($sign -eq 1) { return $null }; return @([System.Numerics.BigInteger]::Zero, $y, [System.Numerics.BigInteger]::One, [System.Numerics.BigInteger]::Zero) }
    $x = [System.Numerics.BigInteger]::ModPow($x2, ($script:P + 3) / 8, $script:P)
    if (-not (Mod-Pos ($x * $x - $x2) $script:P).IsZero) { $x = Mod-Pos ($x * $script:SqrtM1) $script:P }
    if (-not (Mod-Pos ($x * $x - $x2) $script:P).IsZero) { return $null }
    if ([int][System.Numerics.BigInteger]::Remainder($x, 2) -ne $sign) { $x = $script:P - $x }
    return @($x, $y, [System.Numerics.BigInteger]::One, (Mod-Pos ($x * $y) $script:P))
}
function Decode-Point([byte[]]$s) {
    if ($s.Length -ne 32) { return $null }
    $sign = ($s[31] -shr 7) -band 1
    $c = $s.Clone(); $c[31] = $c[31] -band 0x7f
    $y = Read-LittleEndian $c
    if ($y -ge $script:P) { return $null }
    return Recover-Point $y $sign
}
function Add-Point($a, $b) {
    $p = $script:P
    $A = Mod-Pos (($a[1] - $a[0]) * ($b[1] - $b[0])) $p
    $B = Mod-Pos (($a[1] + $a[0]) * ($b[1] + $b[0])) $p
    $C = Mod-Pos ($a[3] * 2 * $script:D * $b[3]) $p
    $Dd = Mod-Pos ($a[2] * 2 * $b[2]) $p
    $E = $B - $A; $F = $Dd - $C; $G = $Dd + $C; $H = $B + $A
    return @((Mod-Pos ($E * $F) $p), (Mod-Pos ($G * $H) $p), (Mod-Pos ($F * $G) $p), (Mod-Pos ($E * $H) $p))
}
function Multiply-Point([System.Numerics.BigInteger]$k, $pt) {
    $q = @([System.Numerics.BigInteger]::Zero, [System.Numerics.BigInteger]::One, [System.Numerics.BigInteger]::One, [System.Numerics.BigInteger]::Zero)
    while ($k.Sign -gt 0) {
        if (-not $k.IsEven) { $q = Add-Point $q $pt }
        $pt = Add-Point $pt $pt
        $k = [System.Numerics.BigInteger]::Divide($k, 2)
    }
    return $q
}
function Equal-Point($a, $b) {
    if (-not (Mod-Pos ($a[0] * $b[2] - $b[0] * $a[2]) $script:P).IsZero) { return $false }
    return (Mod-Pos ($a[1] * $b[2] - $b[1] * $a[2]) $script:P).IsZero
}
function ConvertFrom-Hex([string]$hex) {
    if ($hex.Length % 2 -ne 0 -or $hex -notmatch '^[0-9a-f]*$') { return $null }
    $out = New-Object byte[] ($hex.Length / 2)
    for ($i = 0; $i -lt $out.Length; $i++) { $out[$i] = [Convert]::ToByte($hex.Substring(2 * $i, 2), 16) }
    return , $out
}
# Test-Ed25519 PUBLIC_HEX SIGNATURE_HEX MESSAGE_BYTES: $true only for a valid signature
function Test-Ed25519([string]$PubHex, [string]$SigHex, [byte[]]$Message) {
    $pub = ConvertFrom-Hex $PubHex; $sig = ConvertFrom-Hex $SigHex
    if ($null -eq $pub -or $null -eq $sig -or $pub.Length -ne 32 -or $sig.Length -ne 64) { return $false }
    $a = Decode-Point $pub
    $r = Decode-Point ([byte[]]$sig[0..31])
    if ($null -eq $a -or $null -eq $r) { return $false }
    $s = Read-LittleEndian ([byte[]]$sig[32..63])
    if ($s -ge $script:L) { return $false }
    $sha = [System.Security.Cryptography.SHA512]::Create()
    $buf = New-Object byte[] (64 + $Message.Length)
    [Array]::Copy($sig, 0, $buf, 0, 32); [Array]::Copy($pub, 0, $buf, 32, 32); [Array]::Copy($Message, 0, $buf, 64, $Message.Length)
    $h = Mod-Pos (Read-LittleEndian ($sha.ComputeHash($buf))) $script:L
    $base = Recover-Point (Mod-Pos (4 * (Inv-P 5)) $script:P) 0
    $left = Multiply-Point $s $base
    $right = Add-Point $r (Multiply-Point $h $a)
    return (Equal-Point $left $right)
}
function Get-Sha256([string]$Path) { return (Get-FileHash -Algorithm SHA256 -LiteralPath $Path).Hash.ToLower() }
if ($env:IYAKKI_PS_LIBONLY -eq "1") { return }

# ---- the install ---------------------------------------------------------------------------------------------------------------
$NoVerifyOn = $NoVerify.IsPresent -or ($env:IYAKKI_NO_VERIFY -eq "1")
$Names = @{ "x86_64" = "x86_64-lean"; "pi5" = "pi5"; "kv260" = "kv260" }
if (-not $Names.ContainsKey($Platform)) { [Console]::Error.WriteLine("usage: install.ps1 [-NoVerify] PLATFORM [VERSION]   (PLATFORM: x86_64, pi5 or kv260)"); exit 2 }
if ($Version -eq "") { $Version = $DefaultVersion }
$Unstamped = "@" + "VERSION@"
if ($Version -eq $Unstamped -or $Version -eq "") { Stop-Install "no version: give it as the second word (for example 0.1.0-alpha.14)" }
if ($Version -notmatch '^[A-Za-z0-9.+-]+$') { Stop-Install "odd characters in the version" }
$Image = "iyakki-$Version-$($Names[$Platform]).img.zst"
$Url = "$ReleaseBase/v$Version"
$Work = if ($env:IYAKKI_WORKDIR) { $env:IYAKKI_WORKDIR } else { ".\iyakki-download-$Version" }
New-Item -ItemType Directory -Force -Path $Work | Out-Null
Set-Location $Work

function Get-Release([string]$Name) {
    Write-Host "downloading $Name"
    try { Invoke-WebRequest -UseBasicParsing -Uri "$Url/$Name" -OutFile $Name } catch { Stop-Install "could not download $Url/$Name" }
}
# the writer is looked for before anything big is downloaded
$Writer = $env:IYAKKI_USBWRITE
$WriterFile = ""
if (-not $Writer) {
    $found = Get-Command "iyakki-usbwrite.exe" -ErrorAction SilentlyContinue
    if ($found) { $Writer = $found.Source } else { $WriterFile = "iyakki-usbwrite-$Version-windows-x86_64.exe" }
}

Get-Release "SHA256SUMS"
Get-Release "SHA256SUMS.sig"

# --- signature: never skipped silently ---
if ($NoVerifyOn) {
    Write-Host "WARNING: the signature of SHA256SUMS is NOT being checked (-NoVerify). The sums below only show that the download is complete and"
    Write-Host "         matches SHA256SUMS; they do NOT show who made SHA256SUMS. Only go on if you got this script and the release from a place you trust."
} else {
    $pubSource = "the IYAKKI release key carried in this script"
    $pub = $DefaultPubKey
    if ($env:IYAKKI_PUBKEY) {
        if (-not (Test-Path -LiteralPath $env:IYAKKI_PUBKEY) -or (Get-Item -LiteralPath $env:IYAKKI_PUBKEY).Length -eq 0) { Stop-Install "the public key file is missing or empty: $($env:IYAKKI_PUBKEY)" }
        $pub = ((Get-Content -LiteralPath $env:IYAKKI_PUBKEY | Where-Object { $_ -notmatch '^\s*#' }) -join "") -replace '\s', ''
        if ($pub.Length -gt 64) { $pub = $pub.Substring(0, 64) }
        $pubSource = "the key in $($env:IYAKKI_PUBKEY)"
    }
    $sig = ((Get-Content -LiteralPath "SHA256SUMS.sig" -Raw) -replace '\s', '')
    if ($pub -notmatch '^[0-9a-f]{64}$' -or $sig -notmatch '^[0-9a-f]{128}$') { Stop-Install "the public key or the signature is not 64 and 128 lower-case hex characters" }
    $sums = [System.IO.File]::ReadAllBytes((Resolve-Path "SHA256SUMS").Path)
    if (Test-Ed25519 $pub $sig $sums) { Write-Host "signature ok (SHA256SUMS signed by $pubSource)" }
    else { Stop-Install "the signature of SHA256SUMS does NOT match the public key: stopping, nothing was written" }
}

# --- download and check ---
$lines = Get-Content -LiteralPath "SHA256SUMS" | ForEach-Object { $f = $_ -split '\s+', 2; if ($f.Count -eq 2) { [pscustomobject]@{ Sum = $f[0].ToLower(); Name = $f[1].Trim().TrimStart('*') } } }
$files = @($lines | Where-Object { $_.Name -eq $Image -or $_.Name.StartsWith("$Image.part-") })
if ($files.Count -eq 0) { Stop-Install "SHA256SUMS lists no $Image : is the version right?" }
foreach ($f in $files) {
    Get-Release $f.Name
    if ((Get-Sha256 $f.Name) -ne $f.Sum) { Stop-Install "a download does not match SHA256SUMS: stopping, nothing was written" }
}
if ($files | Where-Object { $_.Name -like "*.part-*" }) {
    Write-Host "joining the parts"
    $out = [System.IO.File]::Create((Join-Path (Get-Location) $Image))
    try { foreach ($f in ($files | Sort-Object Name)) { $in = [System.IO.File]::OpenRead((Resolve-Path $f.Name).Path); try { $in.CopyTo($out) } finally { $in.Dispose() } } } finally { $out.Dispose() }
    Get-Release "SHA256SUMS-joined"
    $want = (Get-Content "SHA256SUMS-joined" | ForEach-Object { $f = $_ -split '\s+', 2; if ($f.Count -eq 2 -and $f[1].Trim().TrimStart('*') -eq $Image) { $f[0].ToLower() } }) | Select-Object -First 1
    if (-not $want -or (Get-Sha256 $Image) -ne $want) { Stop-Install "the joined image does not match SHA256SUMS-joined: stopping" }
    Write-Host "joined image ok"
    foreach ($f in $files) { Remove-Item -LiteralPath $f.Name -Force }
}

# --- the writer ---
if (-not $Writer) {
    Get-Release $WriterFile
    $row = $lines | Where-Object { $_.Name -eq $WriterFile } | Select-Object -First 1
    if (-not $row) { Stop-Install "SHA256SUMS lists no $WriterFile" }
    if ((Get-Sha256 $WriterFile) -ne $row.Sum) { Stop-Install "iyakki-usbwrite does not match SHA256SUMS" }
    $Writer = (Resolve-Path $WriterFile).Path
}

# --- the person chooses the disk; this script never answers for them ---
Write-Host ""
Write-Host "Disks that may be written (the writer lists only removable USB disks, and says why it leaves out the others):"
& $Writer list
if ($LASTEXITCODE -ne 0) { Stop-Install "the disk list failed" }
Write-Host ""
$disk = Read-Host "Type the name of the disk to ERASE and write $Image to (for example PhysicalDrive2), or press Enter to stop"
if ([string]::IsNullOrWhiteSpace($disk)) { Stop-Install "no disk named: nothing was written" }
$disk = $disk.Trim()
if ($disk -notmatch '^[A-Za-z0-9\\./_-]+$') { Stop-Install "that is not a disk name: nothing was written" }
# the writer shows what it will erase and asks you to type the name again
& $Writer write $Image $disk
exit $LASTEXITCODE

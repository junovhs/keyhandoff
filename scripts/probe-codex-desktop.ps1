# Run in PowerShell 7 on Windows from a disposable folder. Diagnostic only.
# Never use this observation to authorize a request.
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or $PSVersionTable.PSVersion.Major -lt 7) {
    throw 'Use PowerShell 7 on Windows.'
}
function Read-ProbeProcess([int]$ProcessNumber) {
    Get-CimInstance Win32_Process -Filter "ProcessId=$ProcessNumber" -Property Name,ProcessId,ParentProcessId,CreationDate
}

function Test-ProbeInstance($Process, $RecordedId, $RecordedTicks) {
    !$Process.HasExited -and $Process.Id -eq $RecordedId -and $Process.StartTime.ToUniversalTime().Ticks -eq $RecordedTicks
}

$caller = Read-ProbeProcess $PID
$hostProcess = Read-ProbeProcess $caller.ParentProcessId
if (!$hostProcess -or $hostProcess.CreationDate -gt $caller.CreationDate) {
    throw 'Parent unavailable or replaced.'
}
# Emit a local comparison value without publishing the PID or start time.
$instance = "$($hostProcess.ProcessId)/$($hostProcess.CreationDate.ToUniversalTime().Ticks)"
$tag = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($instance)))
"Immediate parent: $($hostProcess.Name). Local comparison only: $tag"

$settings = [Diagnostics.ProcessStartInfo]::new()
$settings.FileName = Join-Path $PSHOME 'pwsh.exe'
$settings.WorkingDirectory = (Get-Location).ProviderPath
$settings.UseShellExecute = $false
$settings.CreateNoWindow = $true
$settings.RedirectStandardInput = $true
$settings.RedirectStandardOutput = $true
$settings.ArgumentList.Add('-NoProfile')
$settings.ArgumentList.Add('-NonInteractive')
$settings.ArgumentList.Add('-Command')
$settings.ArgumentList.Add('[Console]::WriteLine((Get-Location).ProviderPath); [void][Console]::ReadLine()')
$children = @()
try {
    foreach ($index in 1..2) {
        $child = [Diagnostics.Process]::Start($settings)
        $children += $child
        if ($child.StandardOutput.ReadLine() -ne $settings.WorkingDirectory) { throw 'Folder mismatch.' }
    }
    $first, $second = $children
    $a = Read-ProbeProcess $first.Id
    $b = Read-ProbeProcess $second.Id
    if ($a.ProcessId -eq $b.ProcessId -or $a.ParentProcessId -ne $PID -or $b.ParentProcessId -ne $PID) {
        throw 'Expected simultaneous siblings.'
    }
    $firstTicks = $first.StartTime.ToUniversalTime().Ticks
    $secondTicks = $second.StartTime.ToUniversalTime().Ticks
    if (!(Test-ProbeInstance $first $a.ProcessId $firstTicks) -or $firstTicks -eq $secondTicks) {
        throw 'Expected distinct, live process instances.'
    }
    $first.StandardInput.Close()
    if (!$first.WaitForExit(5000) -or $first.ExitCode -ne 0 -or $second.HasExited) {
        throw 'Independent process termination failed.'
    }
    'PASS: simultaneous same-folder shells share a parent that survives one exit.'
    # Model a recycled numeric ID using the second live handle and a stale timestamp.
    if ((Test-ProbeInstance $first $a.ProcessId $firstTicks) -or
        (Test-ProbeInstance $second $b.ProcessId $firstTicks) -or
        !(Test-ProbeInstance $second $b.ProcessId $secondTicks)) {
        throw 'Unexpected instance match after exit or simulated reuse.'
    }
    'PASS: exited instance and simulated PID reuse rejected by diagnostic.'
} finally {
    foreach ($child in $children) {
        $child.StandardInput.Close()
        if (!$child.WaitForExit(5000)) { $child.Kill() }
        $child.Dispose()
    }
}

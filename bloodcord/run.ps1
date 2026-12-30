# PowerShell 7 on Windows. Preview unless explicitly started with -Live.
param([switch]$Live)
$ErrorActionPreference = 'Stop'
$OutputEncoding = [Text.UTF8Encoding]::new($false)

function Get-Icon($Category, $Name) {
    # Only the simple single-quoted match arrays used by these hardware entries.
    $best = -1000
    $url = ''
    foreach ($file in Get-ChildItem "$PSScriptRoot/../db/$Category/*.toml") {
        $raw = Get-Content -Raw $file
        if ($raw -notmatch '(?m)^match = \[(.*)\]') { continue }
        $patterns = [regex]::Matches($Matches[1], "'([^']+)'")
        $priority = if ($raw -match '(?m)^priority = (-?\d+)') { [int]$Matches[1] } else { 0 }
        if ($priority -le $best -or $raw -notmatch '(?m)^icon = "([\w.-]+)"') { continue }
        $icon = $Matches[1]
        foreach ($pattern in $patterns) {
            if ($Name -match $pattern.Groups[1].Value) {
                $best = $priority
                $url = "https://fetchcord.org/FetchCord/icons/$Category/$icon"
                break
            }
        }
    }
    $url
}

function Send-Frame($Writer, $Opcode, $Body) {
    $bytes = [Text.Encoding]::UTF8.GetBytes([string]$Body)
    $Writer.Write([int]$Opcode)
    $Writer.Write([int]$bytes.Length)
    $Writer.Write($bytes)
    $Writer.Flush()
}

function Wait-Reply($Reader, $Writer, $Nonce) {
    while ($true) {
        $op = $Reader.ReadInt32()
        $size = $Reader.ReadInt32()
        if ($size -lt 0 -or $size -gt 1048576) { throw 'Invalid Discord frame length' }
        $bytes = $Reader.ReadBytes($size)
        if ($bytes.Length -ne $size) { throw 'Incomplete Discord frame' }
        $body = [Text.Encoding]::UTF8.GetString($bytes)
        if ($op -eq 3) { Send-Frame $Writer 4 $body; continue }
        if ($op -eq 2) { throw "Discord disconnected: $body" }
        if ($op -ne 1) { continue }
        $msg = ConvertFrom-Json -InputObject $body
        if ($msg.evt -eq 'ERROR') { throw $msg.data.message }
        if (!$Nonce -and $msg.evt -eq 'READY') { return }
        if ($Nonce -and $msg.nonce -eq $Nonce) { return }
    }
}

function Open-Discord {
    foreach ($i in 0..9) {
        $client = [IO.Pipes.NamedPipeClientStream]::new('.', "discord-ipc-$i", 'InOut')
        try { $client.Connect(100); return $client }
        catch [TimeoutException] { $client.Dispose() }
    }
    throw 'Start Discord desktop first.'
}

function Start-BloodCord {
    $os = (Get-CimInstance Win32_OperatingSystem).Caption
    $cpu = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name.Trim()
    $gpu = [string](Get-CimInstance Win32_VideoController | Select-Object -First 1).Name
    $info = @{
        os = $os; cpu = $cpu; gpu = $gpu; pid = $PID; turn = 0
        os_icon = Get-Icon os $os
        cpu_icon = Get-Icon cpu $cpu
        gpu_icon = Get-Icon gpu $gpu
    }
    $pipe = $null
    try {
        if ($Live) {
            $pipe = Open-Discord
            $reader = [IO.BinaryReader]::new($pipe)
            $writer = [IO.BinaryWriter]::new($pipe)
            Send-Frame $writer 0 '{"v":1,"client_id":"1581139672741191713"}'
            Wait-Reply $reader $writer $null
        }
        do {
            $mem = Get-CimInstance Win32_OperatingSystem
            $total = $mem.TotalVisibleMemorySize
            $info.ram = '{0:N1} / {1:N1} GiB' -f (($total - $mem.FreePhysicalMemory) / 1MB), ($total / 1MB)
            $json = $info | ConvertTo-Json -Compress | & "$PSScriptRoot/bloodcord.exe"
            if ($LASTEXITCODE -ne 0) { throw 'BloodCord failed to generate a card' }
            $request = $json | ConvertFrom-Json
            if ($Live) {
                Send-Frame $writer 1 $json
                Wait-Reply $reader $writer $request.nonce
                Start-Sleep -Seconds 15
            } else {
                $request.args.activity | ConvertTo-Json -Depth 4
            }
            $info.turn++
        } while ($Live -or $info.turn -lt $(if ($gpu) { 3 } else { 2 }))
    } finally {
        if ($pipe) { $pipe.Dispose() }
    }
}

if ($MyInvocation.InvocationName -ne '.') { Start-BloodCord }

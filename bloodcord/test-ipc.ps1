# Exercise the live path with a private pipe, never a Discord endpoint.
. "$PSScriptRoot/run.ps1" -Live
$Live = $true
$name = "bloodcord-test-$PID"
$server = [IO.Pipes.NamedPipeServerStream]::new($name, 'InOut', 1, 'Byte', 'None', 65536, 65536)
function Open-Discord {
    $client = [IO.Pipes.NamedPipeClientStream]::new('.', $name, 'InOut')
    $client.Connect(1000)
    $server.WaitForConnection()
    $writer = [IO.BinaryWriter]::new($server)
    Send-Frame $writer 3 'ping'
    Send-Frame $writer 1 '{"evt":"READY"}'
    Send-Frame $writer 1 '{"nonce":"blood-0"}'
    Send-Frame $writer 2 '{"message":"end of test"}'
    $client
}
function Start-Sleep($Seconds) {
    if ($Seconds -ne 15) { throw 'Unexpected refresh interval' }
}
function Read-Frame($Opcode) {
    if ($reader.ReadInt32() -ne $Opcode) { throw "Expected opcode $Opcode" }
    [Text.Encoding]::UTF8.GetString($reader.ReadBytes($reader.ReadInt32()))
}
try {
    try { Start-BloodCord; throw 'Expected disconnect' }
    catch { if ($_.Exception.Message -notlike 'Discord disconnected:*end of test*') { throw } }
    $reader = [IO.BinaryReader]::new($server)
    $hello = Read-Frame 0 | ConvertFrom-Json
    if ($hello.v -ne 1 -or !$hello.client_id) { throw 'Bad handshake' }
    if ((Read-Frame 4) -ne 'ping') { throw 'Bad pong' }
    foreach ($turn in 0..1) {
        $frame = Read-Frame 1 | ConvertFrom-Json
        if ($frame.cmd -ne 'SET_ACTIVITY' -or $frame.nonce -ne "blood-$turn" -or
            $frame.args.pid -ne $PID -or !$frame.args.activity.details) { throw 'Bad activity' }
    }
    'IPC smoke test passed'
} finally { $server.Dispose() }

# NoProfile session only. Preserve PSReadLine editing and the normal prompt.
if (-not (Test-Path Function:\PSConsoleHostReadLine)) {
    Import-Module PSReadLine -ErrorAction SilentlyContinue
}
if (Test-Path Function:\PSConsoleHostReadLine) {
    $global:InitdReadLine = $function:PSConsoleHostReadLine
    $global:InitdPrompt = $function:prompt
    function global:PSConsoleHostReadLine {
        $line = & $global:InitdReadLine
        $text = if ($line -and $line.Length -le 2048 -and $line -notmatch '^\s|[\x00-\x1f]') {
            $line.Replace('%','%25').Replace(';','%3B')
        } else { '' }
        [Console]::Write("$([char]27)]1337;initd;__TAG__;begin;$text$([char]7)")
        return $line
    }
    function global:prompt {
        $ok = $?
        $code = if ($ok) { 0 } elseif ($LASTEXITCODE) { $LASTEXITCODE } else { 1 }
        [Console]::Write("$([char]27)]1337;initd;__TAG__;end;$code$([char]7)")
        $dir = $PWD.ProviderPath.Replace('%','%25').Replace(';','%3B')
        [Console]::Write("$([char]27)]1337;initd;__TAG__;folder;$dir$([char]7)")
        & $global:InitdPrompt
    }
}

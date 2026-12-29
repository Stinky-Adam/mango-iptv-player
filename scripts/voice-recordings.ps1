# Speaks searches into files with Windows' own voices, to test voice search without a microphone.
# Give it a folder with say.txt, with one search on each line. For the test, put titles.txt in there too: names from a playlist.
# Then run test_recordings (src-tauri/src/voice/test_voice.rs) with MANGOIPTV_VOICE_FILES set to that folder.
param([Parameter(Mandatory)][string]$Folder)
Add-Type -AssemblyName System.Speech
$format = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(16000, [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen, [System.Speech.AudioFormat.AudioChannel]::Mono)
$speaker = New-Object System.Speech.Synthesis.SpeechSynthesizer
foreach ($voice in $speaker.GetInstalledVoices()) {
  $speaker.SelectVoice($voice.VoiceInfo.Name)
  foreach ($search in Get-Content (Join-Path $Folder 'say.txt')) {
    $name = $search -replace '[\\/:*?"<>|]', ''
    $speaker.SetOutputToWaveFile((Join-Path $Folder "${name}_$($voice.VoiceInfo.Culture).wav"), $format)
    $speaker.Speak($search)
  }
}
$speaker.Dispose()

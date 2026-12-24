Option Explicit
' Starts Inkpill silently (no console window).
Dim shell, fso, repoDir, exePath
Set shell = CreateObject("WScript.Shell")
Set fso = CreateObject("Scripting.FileSystemObject")
repoDir = fso.GetParentFolderName(WScript.ScriptFullName)
exePath = repoDir & "\target\release\inkpill.exe"
If Not fso.FileExists(exePath) Then
    MsgBox "inkpill.exe not found. Build it first with: cargo build --release", 48, "Inkpill"
    WScript.Quit 1
End If
shell.CurrentDirectory = repoDir
shell.Run """" & exePath & """", 0, False

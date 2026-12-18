Option Explicit
' Starts Islet silently (no console window).
Dim shell, fso, repoDir, exePath
Set shell = CreateObject("WScript.Shell")
Set fso = CreateObject("Scripting.FileSystemObject")
repoDir = fso.GetParentFolderName(WScript.ScriptFullName)
exePath = repoDir & "\target\release\islet.exe"
If Not fso.FileExists(exePath) Then
    MsgBox "islet.exe not found. Build it first with: cargo build --release", 48, "Islet"
    WScript.Quit 1
End If
shell.CurrentDirectory = repoDir
shell.Run """" & exePath & """", 0, False

# Driver for windows-picker.mjs. Restrict input to the file dialog owned
# by this test's Edge process, and only select the synthetic DXFs.
param([int]$BrowserId, [string]$Drawings)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class NativePicker {
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr window, uint flags);
}
'@
function Get-TestDialog {
    $handle = [NativePicker]::GetForegroundWindow()
    if ($handle -eq [IntPtr]::Zero) { return }
    $dialog = [Windows.Automation.AutomationElement]::FromHandle($handle)
    if ($dialog.Current.ClassName -ne '#32770') { return }
    $owner = [Windows.Automation.AutomationElement]::FromHandle([NativePicker]::GetAncestor($handle, 3))
    if ($owner.Current.ProcessId -eq $BrowserId) { return $dialog }
}
function Send-PickerKeys([string]$keys) {
    if ($null -eq (Get-TestDialog)) { throw 'The test dialog lost focus.' }
    [Windows.Forms.SendKeys]::SendWait($keys)
}
$end = [DateTime]::UtcNow.AddSeconds(15)
do {
    Start-Sleep -Milliseconds 150
    $dialog = Get-TestDialog
} until ($dialog -or [DateTime]::UtcNow -gt $end)
if (!$dialog) { throw 'No Windows Open dialog for this Edge process.' }
try {
    # The shell's address bar may be a breadcrumb widget without ValuePattern.
    # The Open dialog also accepts a folder in its File name edit control.
    $edits = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ControlTypeProperty, [Windows.Automation.ControlType]::Edit)
    $end = [DateTime]::UtcNow.AddSeconds(6)
    do {
        Start-Sleep -Milliseconds 200
        $fields = $dialog.FindAll([Windows.Automation.TreeScope]::Descendants, $edits)
        $name = $fields | Where-Object {
            $_.Current.Name -like 'File name*' -or $_.Current.AutomationId -eq '1148'
        } | Select-Object -First 1
    } until ($name -or [DateTime]::UtcNow -gt $end)
    if (!$name) {
        $fields | ForEach-Object { Write-Output "Edit control $($_.Current.AutomationId) $($_.Current.Name)" }
        throw 'No File name edit control in the Open dialog.'
    }
    $name.SetFocus()
    $field = $name.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
    $field.SetValue($Drawings)
    if ($field.Current.Value -ne $Drawings) { throw 'The Open dialog did not accept the sample folder.' }
    Write-Output 'Entered the synthetic DXF folder in the File name field.'
    Send-PickerKeys '{ENTER}'
    $condition = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ControlTypeProperty, [Windows.Automation.ControlType]::ListItem)
    $end = [DateTime]::UtcNow.AddSeconds(12)
    do {
        Start-Sleep -Milliseconds 250
        $items = @($dialog.FindAll([Windows.Automation.TreeScope]::Descendants, $condition) |
            Where-Object { $_.Current.Name -match '^NB-Test-\d\d(\.dxf)?$' })
    } until ($items.Count -eq 24 -or [DateTime]::UtcNow -gt $end)
    if ($items.Count -ne 24) { throw "Expected 24 sample drawings in the file list, found $($items.Count)." }
    $items[0].SetFocus()
    Send-PickerKeys '^a'
    Start-Sleep -Milliseconds 300
    $selected = @($items | Where-Object {
        $_.GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern).Current.IsSelected
    })
    if ($selected.Count -ne 24) { throw "Ctrl+A selected $($selected.Count) of 24 drawings." }
    Write-Output 'Windows Open dialog confirmed 24 separate DXFs selected with Ctrl+A.'
    Send-PickerKeys '{ENTER}'
} catch {
    if (Get-TestDialog) { Send-PickerKeys '{ESC}' }
    throw
}

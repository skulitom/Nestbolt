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
    # File name can be an owner-drawn combo without an Edit child.
    # Alt+N activates it on the English Windows runner. Escape SendKeys
    # metacharacters in paths such as the runner's RUNNER~1 directory.
    Start-Sleep -Milliseconds 750
    Write-Output "Native dialog $($dialog.Current.Name)"
    Send-PickerKeys '%n'
    Start-Sleep -Milliseconds 300
    $focused = [Windows.Automation.AutomationElement]::FocusedElement
    Write-Output "File name focus $($focused.Current.ClassName) $($focused.Current.AutomationId)"
    Send-PickerKeys '^a'
    Send-PickerKeys ([regex]::Replace($Drawings, '[+^%~(){}\[\]]', '{$&}'))
    Send-PickerKeys '{ENTER}'
    $condition = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ControlTypeProperty, [Windows.Automation.ControlType]::ListItem)
    $end = [DateTime]::UtcNow.AddSeconds(12)
    do {
        Start-Sleep -Milliseconds 250
        $items = @($dialog.FindAll([Windows.Automation.TreeScope]::Descendants, $condition) |
            Where-Object { $_.Current.Name -match '^NB-Test-\d\d(\.dxf)?$' })
    } until ($items.Count -eq 24 -or [DateTime]::UtcNow -gt $end)
    if ($items.Count -ne 24) {
        $focused = [Windows.Automation.AutomationElement]::FocusedElement
        Write-Output "After navigation $($focused.Current.ClassName) $($focused.Current.AutomationId)"
        throw "Expected 24 sample drawings in the file list, found $($items.Count)."
    }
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

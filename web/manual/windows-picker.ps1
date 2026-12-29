# Driver for windows-picker.spec.ts. Only interact with this test's Edge
# process and its native picker, using the generated sample directory.
param([int]$BrowserId, [string]$Drawings, [switch]$Folder)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class NativePicker {
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr window, uint flags);
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr dialog, int id);
    [DllImport("user32.dll")] private static extern bool IsChild(IntPtr parent, IntPtr child);
    [DllImport("user32.dll")] private static extern bool PostMessage(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);
    public static void ConfirmFolder(IntPtr dialog, IntPtr button) {
        // The folder picker exposes a native split button without UIA Invoke.
        if (dialog != GetForegroundWindow() || !IsChild(dialog, button) || button != GetDlgItem(dialog, 1)
            || !PostMessage(button, 0x00F5, IntPtr.Zero, IntPtr.Zero)) // BM_CLICK on the verified IDOK only
            throw new InvalidOperationException("Could not confirm the test folder in the active dialog.");
    }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr SendMessage(IntPtr window, uint message, int count, System.Text.StringBuilder text);
    public static string SelectedFiles(IntPtr dialog, IntPtr edit) {
        if (!IsChild(dialog, edit) || dialog != GetForegroundWindow())
            throw new InvalidOperationException("The file name field does not belong to the active test dialog.");
        var names = new System.Text.StringBuilder(4096);
        SendMessage(edit, 0x000D, names.Capacity, names); // WM_GETTEXT on the File name edit only
        return names.ToString();
    }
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
function Select-TestFolder($dialog) {
    # Navigate to the parent and select the exact, randomly named sample
    # directory. Never accept the folder that the dialog starts in.
    $name = Split-Path -Leaf $Drawings
    if ($name -cnotmatch '^Nestbolt drawings-[a-zA-Z0-9]{6}$') { throw 'Expected a generated test folder.' }
    Send-PickerKeys '%d'
    Start-Sleep -Milliseconds 300
    if ([Windows.Automation.AutomationElement]::FocusedElement.Current.ClassName -ne 'Edit') {
        throw 'Expected the address bar edit.'
    }
    Send-PickerKeys '^a'
    Send-PickerKeys ([regex]::Replace((Split-Path -Parent $Drawings), '[+^%~(){}\[\]]', '{$&}'))
    Send-PickerKeys '{ENTER}'
    $items = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ControlTypeProperty, [Windows.Automation.ControlType]::ListItem)
    $scope = [Windows.Automation.TreeScope]::Descendants
    $end = [DateTime]::UtcNow.AddSeconds(10)
    do {
        Start-Sleep -Milliseconds 250
        $rows = @($dialog.FindAll($scope, $items) | Where-Object { $_.Current.Name -ceq $name })
    } until ($rows.Count -or [DateTime]::UtcNow -gt $end)
    if ($rows.Count -ne 1) { throw 'Could not identify the unique sample folder.' }
    $rows[0].SetFocus()
    $entry = $rows[0].GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern)
    $entry.Select()
    Start-Sleep -Milliseconds 250
    # Edge sets its own label for the folder action. IDOK (1) belongs to
    # this native dialog regardless of how that label is exposed to UIA.
    $window = [IntPtr]$dialog.Current.NativeWindowHandle
    $ok = [NativePicker]::GetDlgItem($window, 1)
    if ($ok -eq [IntPtr]::Zero) { throw 'No IDOK control in the Windows folder dialog.' }
    $pick = [Windows.Automation.AutomationElement]::FromHandle($ok)
    if ($pick.Current.ClassName -ne 'Button' -or !$pick.Current.IsEnabled) {
        throw "Unexpected IDOK control in folder dialog: $($pick.Current.ClassName)."
    }
    if (!$entry.Current.IsSelected -or [NativePicker]::GetForegroundWindow() -ne $window -or !(Get-TestDialog)) {
        throw 'The sample folder is not selected in the active test picker.'
    }
    Write-Output "Selected the generated folder with the native $($pick.Current.Name) button."
    [NativePicker]::ConfirmFolder($window, $ok)

    # Edge can ask a second time. Invoke only the Upload button on the
    # foreground test browser prompt that names this exact sample folder.
    $buttons = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ControlTypeProperty, [Windows.Automation.ControlType]::Button)
    $end = [DateTime]::UtcNow.AddSeconds(10)
    $foundButton = $false
    $foundPrompt = $false
    $readyAfter = $null
    $invoked = $false
    do {
        Start-Sleep -Milliseconds 300
        $handle = [NativePicker]::GetForegroundWindow()
        if ($handle -eq [IntPtr]::Zero) { continue }
        $win = [Windows.Automation.AutomationElement]::FromHandle($handle)
        if ($win.Current.ProcessId -ne $BrowserId -or $win.Current.ClassName -notlike 'Chrome_WidgetWin*') { continue }
        $upload = @($win.FindAll($scope, $buttons) | Where-Object { $_.Current.Name -match '^Upload( folder)?$' })
        if ($upload.Count -eq 1) { $foundButton = $true }
        $named = $win.FindAll($scope, [Windows.Automation.Condition]::TrueCondition) |
            Where-Object { $_.Current.Name -clike "*$name*" }
        if ($invoked -and !$upload.Count) { return }
        if ($named) { $foundPrompt = $true }
        if (!$named -or $upload.Count -ne 1 -or [NativePicker]::GetForegroundWindow() -ne $handle) { continue }
        # A new Edge prompt can ignore immediate input. Wait and recheck the
        # foreground window, exact sample name and enabled action before use.
        if (!$readyAfter) { $readyAfter = [DateTime]::UtcNow.AddMilliseconds(1200); continue }
        if ([DateTime]::UtcNow -lt $readyAfter -or !$upload[0].Current.IsEnabled) { continue }
        if (!$invoked) {
            $upload[0].GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
            Write-Output 'Pressed Upload for the sample folder in Edge.'
            $invoked = $true
            Start-Sleep -Milliseconds 1200
            continue
        }
        # If this Edge build did not act on Invoke, the exact prompt must
        # still be visible, with keyboard focus on its Upload button.
        $upload[0].SetFocus()
        Start-Sleep -Milliseconds 200
        if (!$upload[0].Current.HasKeyboardFocus -or [NativePicker]::GetForegroundWindow() -ne $handle) {
            throw 'Could not focus Upload in the test browser.'
        }
        [Windows.Forms.SendKeys]::SendWait(' ')
        Write-Output 'Activated the focused Upload button by keyboard.'
        return
    } until ([DateTime]::UtcNow -gt $end)
    # The browser test must still see the exact folder and verify its contents.
    Write-Output "Sample name visible: $foundPrompt. Upload button visible: $foundButton. Checking the folder in Nestbolt."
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
    if ($Folder) { Select-TestFolder $dialog; return }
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
    } until ($items.Count -or [DateTime]::UtcNow -gt $end)
    if (!$items.Count) { throw 'No sample DXFs in the Open dialog.' }
    # Windows virtualizes offscreen rows. The File name field lists the
    # entire selection, including entries below the fold.
    Write-Output "Found $($items.Count) visible sample rows."
    $items[0].SetFocus()
    Send-PickerKeys '^a'
    Start-Sleep -Milliseconds 300
    Send-PickerKeys '%n'
    Start-Sleep -Milliseconds 300
    $focused = [Windows.Automation.AutomationElement]::FocusedElement
    if ($focused.Current.ClassName -ne 'Edit' -or $focused.Current.AutomationId -ne '1148') {
        throw "Expected the File name edit, got $($focused.Current.ClassName) $($focused.Current.AutomationId)."
    }
    $names = [NativePicker]::SelectedFiles($dialog.Current.NativeWindowHandle, $focused.Current.NativeWindowHandle)
    $selected = @([regex]::Matches($names, 'NB-Test-\d\d') | ForEach-Object { $_.Value } | Sort-Object -Unique)
    if ($selected.Count -ne 24) { throw "Ctrl+A selected $($selected.Count) of 24 drawings in File name." }
    Write-Output 'Windows Open dialog confirmed 24 separate DXFs selected with Ctrl+A.'
    Send-PickerKeys '{ENTER}'
} catch {
    if (Get-TestDialog) { Send-PickerKeys '{ESC}' }
    throw
}

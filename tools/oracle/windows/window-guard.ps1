# Ends one Excel, by its process id and start time, the moment it shows any
# window, and writes what the window was to a log: for scripts whose Excel
# is hidden and must stay so.
param([int]$ExcelPid,[long]$Started,[string]$Log,[int]$Seconds=300)
Add-Type @'
using System;using System.Text;using System.Collections.Generic;using System.Runtime.InteropServices;
public class G{
 public delegate bool P(IntPtr h,IntPtr l);
 [DllImport("user32.dll")] static extern bool EnumWindows(P p,IntPtr l);
 [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr h,P p,IntPtr l);
 [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h,out uint p);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h,StringBuilder s,int n);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h,StringBuilder s,int n);
 [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
 static string C(IntPtr h){var s=new StringBuilder(256);GetClassName(h,s,256);return s.ToString();}
 static string T(IntPtr h){var s=new StringBuilder(1024);GetWindowText(h,s,1024);return s.ToString();}
 public static List<string> Scan(uint pid){var o=new List<string>();
  EnumWindows((h,l)=>{uint p;GetWindowThreadProcessId(h,out p);if(p!=pid||!IsWindowVisible(h))return true;
   var line=C(h)+" ["+T(h)+"]";
   EnumChildWindows(h,(k,m)=>{line+=" {"+C(k)+":"+T(k)+"}";return true;},IntPtr.Zero);
   o.Add(line);return true;},IntPtr.Zero);return o;}
}
'@
$end=(Get-Date).AddSeconds($Seconds)
while((Get-Date) -lt $end){
 $p = Get-Process -Id $ExcelPid -ErrorAction SilentlyContinue
 if(-not $p -or $p.ProcessName -ne 'EXCEL' -or $p.StartTime.Ticks -ne $Started){ break }
 $seen=[G]::Scan($ExcelPid)
 if($seen.Count -gt 0){
  Stop-Process -Id $ExcelPid -Force -Confirm:$false
  foreach($l in $seen){ ("WINDOW " + ($l -replace '\s+',' ')) | Add-Content $Log }
  break
 }
 Start-Sleep -Milliseconds 120
}

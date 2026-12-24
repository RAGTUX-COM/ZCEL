# Answers the boxes one Excel puts up while a script waits for it, and
# writes what each said to a log, one line each. Only windows of the
# process id given are looked at.
param([int]$ExcelPid,[string]$Log,[int]$Seconds=600)
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type @'
using System;using System.Text;using System.Collections.Generic;using System.Runtime.InteropServices;
public class D{
 public delegate bool P(IntPtr h,IntPtr l);
 [DllImport("user32.dll")] static extern bool EnumWindows(P p,IntPtr l);
 [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr h,P p,IntPtr l);
 [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h,out uint p);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h,StringBuilder s,int n);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h,StringBuilder s,int n);
 [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);
 static string C(IntPtr h){var s=new StringBuilder(256);GetClassName(h,s,256);return s.ToString();}
 // What an Office box says and offers, and its first button pressed.
 static string Answer(IntPtr h){string said="",buttons="";try{
  System.Windows.Automation.AutomationElement first=null;
  foreach(System.Windows.Automation.AutomationElement e in System.Windows.Automation.AutomationElement.FromHandle(h).FindAll(System.Windows.Automation.TreeScope.Descendants,System.Windows.Automation.Condition.TrueCondition)){
   var kind=e.Current.ControlType;
   if(kind==System.Windows.Automation.ControlType.Text)said+=e.Current.Name;
   if(kind==System.Windows.Automation.ControlType.Button&&e.Current.Name!="Close"&&e.Current.Name!="Context help"){buttons+=" ["+e.Current.Name+"]";if(first==null)first=e;}
  }
  if(first!=null)((System.Windows.Automation.InvokePattern)first.GetCurrentPattern(System.Windows.Automation.InvokePattern.Pattern)).Invoke();
  }catch(Exception){}return said+buttons;}
 static string T(IntPtr h){var s=new StringBuilder(1024);GetWindowText(h,s,1024);return s.ToString();}
 public static List<string> Scan(uint pid,bool close){var o=new List<string>();
  EnumWindows((h,l)=>{uint p;GetWindowThreadProcessId(h,out p);if(p!=pid||!IsWindowVisible(h))return true;var c=C(h);
   if(c=="XLMAIN"||c=="MsoSplash")return true;
   var line=c+" ["+T(h)+"]";IntPtr btn=IntPtr.Zero;
   EnumChildWindows(h,(k,m)=>{line+=" {"+C(k)+":"+T(k)+"}";if(C(k)=="Button"&&(btn==IntPtr.Zero||T(k)=="&End"))btn=k;return true;},IntPtr.Zero);
   if(c=="NUIDialog"){line=Answer(h);if(line!="")o.Add(line);return true;}
   o.Add(line);
   if(close){ if(btn!=IntPtr.Zero)PostMessage(btn,0xF5,IntPtr.Zero,IntPtr.Zero);else PostMessage(h,0x10,IntPtr.Zero,IntPtr.Zero);}
   return true;},IntPtr.Zero);return o;}
}
'@ -ReferencedAssemblies UIAutomationClient, UIAutomationTypes, System.Runtime, System.Collections, System.Runtime.InteropServices, WindowsBase
$end=(Get-Date).AddSeconds($Seconds)
while((Get-Date) -lt $end -and (Get-Process -Id $ExcelPid -ErrorAction SilentlyContinue)){
 foreach($l in [D]::Scan($ExcelPid,$true)){ ($l -replace '\s+', ' ') | Add-Content $Log }
 Start-Sleep -Milliseconds 300
}

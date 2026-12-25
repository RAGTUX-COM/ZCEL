# Has COM try a call again for up to half a minute when Excel turns it away
# because it is busy (after an open or a refresh), so that a script need not
# wrap each call. Dot-source it on PowerShell's own thread, which is a
# single-threaded apartment as message filters need.
if (-not ('ZcelOracle.RetryFilter' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
namespace ZcelOracle {
    [ComImport, Guid("00000016-0000-0000-C000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface IOleMessageFilter {
        [PreserveSig] int HandleInComingCall(int type, IntPtr caller, int ticks, IntPtr info);
        [PreserveSig] int RetryRejectedCall(IntPtr callee, int ticks, int kind);
        [PreserveSig] int MessagePending(IntPtr callee, int ticks, int kind);
    }
    public class RetryFilter : IOleMessageFilter {
        [DllImport("ole32.dll")]
        static extern int CoRegisterMessageFilter(IOleMessageFilter filter, out IOleMessageFilter old);
        static readonly RetryFilter It = new RetryFilter();
        public static void Register() {
            IOleMessageFilter old;
            int result = CoRegisterMessageFilter(It, out old);
            if (result != 0) Marshal.ThrowExceptionForHR(result);
        }
        public int HandleInComingCall(int type, IntPtr caller, int ticks, IntPtr info) { return 0; }
        public int RetryRejectedCall(IntPtr callee, int ticks, int kind) { return ticks < 30000 ? 150 : -1; }
        public int MessagePending(IntPtr callee, int ticks, int kind) { return 2; }
    }
}
'@
}
[ZcelOracle.RetryFilter]::Register()

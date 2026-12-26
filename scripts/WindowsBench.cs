// Compiled by Windows PowerShell Add-Type. Keep compatible with .NET 3.5.
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using System.Threading;

public sealed class FoldCapSample
{
    [StructLayout(LayoutKind.Sequential)]
    private struct Counters
    {
        public uint Size, Faults;
        public UIntPtr PeakWorkingSet, WorkingSet, PeakPaged, Paged, PeakNonPaged,
            NonPaged, PageFile, PeakPageFile, PrivateUsage;
    }

    [DllImport("psapi.dll")]
    private static extern bool GetProcessMemoryInfo(IntPtr process, out Counters counters, uint size);

    public string Status = "launch_failed";
    public string Layout = "";
    public DateTime StartUtc;
    public long StartTicks, ReadyTicks;
    public int Samples;
    public ulong PeakWorkingSet, MaxPrivate;
    public int ExitCode = -1;

    public static FoldCapSample Run(string exe)
    {
        FoldCapSample result = new FoldCapSample();
        using (Process child = new Process())
        {
            child.StartInfo.FileName = exe;
            child.StartInfo.Arguments = "gui --json --no-clipboard";
            child.StartInfo.UseShellExecute = false;
            child.StartInfo.CreateNoWindow = true;
            child.StartInfo.EnvironmentVariables["FOLDCAP_BENCH"] = "1";
            child.StartInfo.RedirectStandardError = true;
            child.StartInfo.RedirectStandardOutput = true;
            uint size = (uint)Marshal.SizeOf(typeof(Counters));
            result.StartUtc = DateTime.UtcNow;
            result.StartTicks = Stopwatch.GetTimestamp();
            try { if (!child.Start()) return result; }
            catch (System.ComponentModel.Win32Exception) { return result; }

            // Drain both streams without storing CLI payloads or diagnostics.
            Thread reader = new Thread(delegate()
            {
                string line;
                while ((line = child.StandardError.ReadLine()) != null)
                {
                    Match m = Regex.Match(line, @"^FOLDCAP_READY ([0-9]+) ([-0-9:|]+)$");
                    if (m.Success && long.TryParse(m.Groups[1].Value, out result.ReadyTicks))
                        result.Layout = m.Groups[2].Value;
                }
            });
            reader.Start();
            child.BeginOutputReadLine();
            bool timeout = false;
            do
            {
                Counters c;
                if (GetProcessMemoryInfo(child.Handle, out c, size))
                {
                    result.Samples++;
                    result.PeakWorkingSet = Math.Max(result.PeakWorkingSet, c.PeakWorkingSet.ToUInt64());
                    result.MaxPrivate = Math.Max(result.MaxPrivate, c.PrivateUsage.ToUInt64());
                }
                if (Stopwatch.GetTimestamp() - result.StartTicks > 60 * Stopwatch.Frequency)
                {
                    timeout = true;
                    try { child.Kill(); } catch (InvalidOperationException) { }
                    break;
                }
            } while (!child.WaitForExit(20));
            child.WaitForExit();
            reader.Join();
            result.ExitCode = child.ExitCode;
            result.Status = timeout ? "timeout" :
                result.ExitCode != 10 ? "unexpected_exit" :
                result.ReadyTicks <= result.StartTicks || result.ReadyTicks > Stopwatch.GetTimestamp() ? "missing_marker" :
                result.Samples == 0 || result.PeakWorkingSet == 0 || result.MaxPrivate == 0 ? "missing_memory" : "ok";
            return result;
        }
    }
}

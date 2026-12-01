using System.Collections.Concurrent;

namespace PeripheralHub.Hardware.Services;

public sealed record DiagnosticLogEntry(DateTimeOffset TimestampUtc, string Source, string Message);

public sealed class HardwareDiagnosticsService
{
    private readonly ConcurrentQueue<DiagnosticLogEntry> _entries = new();
    private const int MaxEntries = 200;

    public void Log(string source, string message)
    {
        _entries.Enqueue(new DiagnosticLogEntry(DateTimeOffset.UtcNow, source, message));
        while (_entries.Count > MaxEntries)
        {
            _entries.TryDequeue(out _);
        }
    }

    public IReadOnlyList<DiagnosticLogEntry> GetEntries() => _entries.ToArray();

    public string ExportText() =>
        string.Join(Environment.NewLine, _entries.Select(e => $"[{e.TimestampUtc:HH:mm:ss}] [{e.Source}] {e.Message}"));
}

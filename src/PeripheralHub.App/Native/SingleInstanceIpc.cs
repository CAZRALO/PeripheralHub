using System.IO;
using System.IO.Pipes;

namespace PeripheralHub.App.Native;

/// <summary>
/// Ensures single-instance execution and handles Taskbar-pin reactivation:
/// Clicking the pinned taskbar icon launches a second instance which signals the
/// already-running instance via Named Pipe to toggle the Flyout or open the Hub!
/// </summary>
internal sealed class SingleInstanceIpc : IDisposable
{
    private const string MutexName = "PeripheralHub_SingleInstance_Mutex_v1";
    private const string PipeName = "PeripheralHub_Activation_Pipe_v1";

    private Mutex? _mutex;
    private CancellationTokenSource? _cts;
    private bool _isPrimary;

    public event Action<string>? ActivationReceived;

    public bool TryAcquirePrimary(string[] args)
    {
        _mutex = new Mutex(true, MutexName, out _isPrimary);
        if (_isPrimary)
        {
            StartPipeServer();
            return true;
        }

        // Signal primary instance
        string command = args.Contains("--show-hub", StringComparer.OrdinalIgnoreCase)
            ? "SHOW_HUB"
            : "ACTIVATE_TASKBAR";

        try
        {
            using var client = new NamedPipeClientStream(".", PipeName, PipeDirection.Out);
            client.Connect(750);
            using var writer = new StreamWriter(client);
            writer.WriteLine(command);
            writer.Flush();
        }
        catch
        {
            // Primary may be shutting down
        }

        return false;
    }

    private void StartPipeServer()
    {
        _cts = new CancellationTokenSource();
        var ct = _cts.Token;
        Task.Run(async () =>
        {
            while (!ct.IsCancellationRequested)
            {
                try
                {
                    await using var server = new NamedPipeServerStream(
                        PipeName,
                        PipeDirection.In,
                        1,
                        PipeTransmissionMode.Byte,
                        PipeOptions.Asynchronous);

                    await server.WaitForConnectionAsync(ct).ConfigureAwait(false);
                    using var reader = new StreamReader(server);
                    string? line = await reader.ReadLineAsync(ct).ConfigureAwait(false);
                    if (!string.IsNullOrWhiteSpace(line))
                    {
                        ActivationReceived?.Invoke(line.Trim());
                    }
                }
                catch (OperationCanceledException)
                {
                    break;
                }
                catch
                {
                    await Task.Delay(150, ct).ConfigureAwait(false);
                }
            }
        }, ct);
    }

    public void Dispose()
    {
        _cts?.Cancel();
        _cts?.Dispose();
        if (_isPrimary)
        {
            try { _mutex?.ReleaseMutex(); } catch { }
        }
        _mutex?.Dispose();
    }
}

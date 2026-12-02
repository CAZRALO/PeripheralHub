using System.Globalization;
using System.Text;
using Microsoft.Data.Sqlite;
using PeripheralHub.Core.Interfaces;
using PeripheralHub.Core.Models;

namespace PeripheralHub.Core.Storage;

public sealed class SqliteBatteryHistoryRepository : IBatteryHistoryRepository
{
    private readonly string _dbPath;
    private readonly string _connectionString;
    private readonly SemaphoreSlim _writeLock = new(1, 1);

    public SqliteBatteryHistoryRepository(string? customDbPath = null)
    {
        if (!string.IsNullOrWhiteSpace(customDbPath))
        {
            _dbPath = customDbPath;
        }
        else
        {
            string dir = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                "PeripheralHub");
            _dbPath = Path.Combine(dir, "history.db");
        }

        _connectionString = new SqliteConnectionStringBuilder
        {
            DataSource = _dbPath,
            Mode = SqliteOpenMode.ReadWriteCreate,
            Cache = SqliteCacheMode.Shared
        }.ToString();
    }

    public string DatabasePath => _dbPath;

    public async Task InitializeAsync(CancellationToken cancellationToken = default)
    {
        string? dir = Path.GetDirectoryName(_dbPath);
        if (!string.IsNullOrWhiteSpace(dir))
            Directory.CreateDirectory(dir);

        await _writeLock.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            await using var conn = new SqliteConnection(_connectionString);
            await conn.OpenAsync(cancellationToken).ConfigureAwait(false);

            await using var cmd = conn.CreateCommand();
            cmd.CommandText = """
                PRAGMA journal_mode=WAL;
                PRAGMA synchronous=NORMAL;

                CREATE TABLE IF NOT EXISTS device_profiles (
                    device_id TEXT PRIMARY KEY,
                    custom_name TEXT NULL,
                    custom_kind INTEGER NULL,
                    is_pinned INTEGER NOT NULL DEFAULT 0,
                    is_hidden INTEGER NOT NULL DEFAULT 0,
                    notifications_enabled INTEGER NOT NULL DEFAULT 1,
                    custom_low_threshold INTEGER NULL,
                    custom_critical_threshold INTEGER NULL,
                    snooze_until_utc TEXT NULL,
                    last_charged_utc TEXT NULL
                );

                CREATE TABLE IF NOT EXISTS battery_logs (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    device_id TEXT NOT NULL,
                    timestamp_utc TEXT NOT NULL,
                    battery_percent INTEGER NOT NULL,
                    charging_state INTEGER NOT NULL,
                    voltage_mv INTEGER NULL
                );

                CREATE INDEX IF NOT EXISTS ix_battery_logs_device_time
                    ON battery_logs(device_id, timestamp_utc);

                CREATE TABLE IF NOT EXISTS charge_sessions (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    device_id TEXT NOT NULL,
                    started_utc TEXT NOT NULL,
                    ended_utc TEXT NULL,
                    start_percent INTEGER NOT NULL,
                    end_percent INTEGER NULL
                );

                CREATE INDEX IF NOT EXISTS ix_charge_sessions_device
                    ON charge_sessions(device_id, started_utc DESC);
                """;
            await cmd.ExecuteNonQueryAsync(cancellationToken).ConfigureAwait(false);
        }
        finally
        {
            _writeLock.Release();
        }
    }

    public async Task RecordReadingAsync(PeripheralDevice device, CancellationToken cancellationToken = default)
    {
        if (!device.IsConnected || device.BatteryPercent is not { } percent || device.IsDemo)
            return;

        DateTimeOffset now = device.LastUpdatedUtc;

        await _writeLock.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            await using var conn = new SqliteConnection(_connectionString);
            await conn.OpenAsync(cancellationToken).ConfigureAwait(false);

            // Check last recorded reading for deduplication
            int? lastPercent = null;
            ChargingState? lastState = null;
            DateTimeOffset? lastTime = null;

            await using (var lastCmd = conn.CreateCommand())
            {
                lastCmd.CommandText = """
                    SELECT battery_percent, charging_state, timestamp_utc
                    FROM battery_logs
                    WHERE device_id = $id
                    ORDER BY id DESC
                    LIMIT 1;
                    """;
                lastCmd.Parameters.AddWithValue("$id", device.Id);

                await using var reader = await lastCmd.ExecuteReaderAsync(cancellationToken).ConfigureAwait(false);
                if (await reader.ReadAsync(cancellationToken).ConfigureAwait(false))
                {
                    lastPercent = reader.GetInt32(0);
                    lastState = (ChargingState)reader.GetInt32(1);
                    if (DateTimeOffset.TryParse(reader.GetString(2), CultureInfo.InvariantCulture, DateTimeStyles.RoundtripKind, out var dt))
                        lastTime = dt;
                }
            }

            bool stateChanged = lastState != device.ChargingState;
            bool percentChanged = lastPercent != percent;
            bool intervalElapsed = lastTime is null || (now - lastTime.Value) >= TimeSpan.FromMinutes(15);

            if (stateChanged || percentChanged || intervalElapsed)
            {
                await using var insertCmd = conn.CreateCommand();
                insertCmd.CommandText = """
                    INSERT INTO battery_logs (device_id, timestamp_utc, battery_percent, charging_state, voltage_mv)
                    VALUES ($id, $ts, $pct, $state, $mv);
                    """;
                insertCmd.Parameters.AddWithValue("$id", device.Id);
                insertCmd.Parameters.AddWithValue("$ts", now.ToString("O"));
                insertCmd.Parameters.AddWithValue("$pct", percent);
                insertCmd.Parameters.AddWithValue("$state", (int)device.ChargingState);
                insertCmd.Parameters.AddWithValue("$mv", (object?)device.VoltageMillivolts ?? DBNull.Value);
                await insertCmd.ExecuteNonQueryAsync(cancellationToken).ConfigureAwait(false);
            }

            // Track charge session transitions
            await UpdateChargeSessionAsync(conn, device.Id, percent, device.ChargingState, lastState, now, cancellationToken).ConfigureAwait(false);
        }
        finally
        {
            _writeLock.Release();
        }
    }

    private static async Task UpdateChargeSessionAsync(
        SqliteConnection conn,
        string deviceId,
        int percent,
        ChargingState currentState,
        ChargingState? previousState,
        DateTimeOffset now,
        CancellationToken ct)
    {
        bool isChargingNow = currentState is ChargingState.Charging or ChargingState.Full;
        bool wasCharging = previousState is ChargingState.Charging or ChargingState.Full;

        if (isChargingNow && !wasCharging)
        {
            await using var openCmd = conn.CreateCommand();
            openCmd.CommandText = """
                INSERT INTO charge_sessions (device_id, started_utc, start_percent)
                VALUES ($id, $ts, $pct);
                """;
            openCmd.Parameters.AddWithValue("$id", deviceId);
            openCmd.Parameters.AddWithValue("$ts", now.ToString("O"));
            openCmd.Parameters.AddWithValue("$pct", percent);
            await openCmd.ExecuteNonQueryAsync(ct).ConfigureAwait(false);
        }
        else if (!isChargingNow && wasCharging)
        {
            await using var closeCmd = conn.CreateCommand();
            closeCmd.CommandText = """
                UPDATE charge_sessions
                SET ended_utc = $ts, end_percent = $pct
                WHERE id = (
                    SELECT id FROM charge_sessions
                    WHERE device_id = $id AND ended_utc IS NULL
                    ORDER BY id DESC LIMIT 1
                );
                """;
            closeCmd.Parameters.AddWithValue("$id", deviceId);
            closeCmd.Parameters.AddWithValue("$ts", now.ToString("O"));
            closeCmd.Parameters.AddWithValue("$pct", percent);
            await closeCmd.ExecuteNonQueryAsync(ct).ConfigureAwait(false);

            await using var profCmd = conn.CreateCommand();
            profCmd.CommandText = """
                INSERT INTO device_profiles (device_id, last_charged_utc)
                VALUES ($id, $ts)
                ON CONFLICT(device_id) DO UPDATE SET last_charged_utc = excluded.last_charged_utc;
                """;
            profCmd.Parameters.AddWithValue("$id", deviceId);
            profCmd.Parameters.AddWithValue("$ts", now.ToString("O"));
            await profCmd.ExecuteNonQueryAsync(ct).ConfigureAwait(false);
        }
    }

    public async Task<IReadOnlyList<BatteryReading>> GetHistoryAsync(
        string deviceId,
        TimeSpan window,
        CancellationToken cancellationToken = default)
    {
        DateTimeOffset cutoff = DateTimeOffset.UtcNow - window;
        var results = new List<BatteryReading>();

        await using var conn = new SqliteConnection(_connectionString);
        await conn.OpenAsync(cancellationToken).ConfigureAwait(false);

        await using var cmd = conn.CreateCommand();
        cmd.CommandText = """
            SELECT timestamp_utc, battery_percent, charging_state, voltage_mv
            FROM battery_logs
            WHERE device_id = $id AND timestamp_utc >= $cutoff
            ORDER BY timestamp_utc ASC;
            """;
        cmd.Parameters.AddWithValue("$id", deviceId);
        cmd.Parameters.AddWithValue("$cutoff", cutoff.ToString("O"));

        await using var reader = await cmd.ExecuteReaderAsync(cancellationToken).ConfigureAwait(false);
        while (await reader.ReadAsync(cancellationToken).ConfigureAwait(false))
        {
            if (!DateTimeOffset.TryParse(reader.GetString(0), CultureInfo.InvariantCulture, DateTimeStyles.RoundtripKind, out var ts))
                continue;

            results.Add(new BatteryReading(
                deviceId,
                ts,
                reader.GetInt32(1),
                (ChargingState)reader.GetInt32(2),
                reader.IsDBNull(3) ? null : reader.GetInt32(3)));
        }

        return results;
    }

    public async Task<IReadOnlyList<ChargeSession>> GetChargeSessionsAsync(
        string deviceId,
        int limit = 20,
        CancellationToken cancellationToken = default)
    {
        var results = new List<ChargeSession>();

        await using var conn = new SqliteConnection(_connectionString);
        await conn.OpenAsync(cancellationToken).ConfigureAwait(false);

        await using var cmd = conn.CreateCommand();
        cmd.CommandText = """
            SELECT id, started_utc, ended_utc, start_percent, end_percent
            FROM charge_sessions
            WHERE device_id = $id
            ORDER BY id DESC
            LIMIT $limit;
            """;
        cmd.Parameters.AddWithValue("$id", deviceId);
        cmd.Parameters.AddWithValue("$limit", limit);

        await using var reader = await cmd.ExecuteReaderAsync(cancellationToken).ConfigureAwait(false);
        while (await reader.ReadAsync(cancellationToken).ConfigureAwait(false))
        {
            DateTimeOffset.TryParse(reader.GetString(1), CultureInfo.InvariantCulture, DateTimeStyles.RoundtripKind, out var start);
            DateTimeOffset? end = null;
            if (!reader.IsDBNull(2) && DateTimeOffset.TryParse(reader.GetString(2), CultureInfo.InvariantCulture, DateTimeStyles.RoundtripKind, out var endDt))
                end = endDt;

            results.Add(new ChargeSession(
                reader.GetInt64(0),
                deviceId,
                start,
                end,
                reader.GetInt32(3),
                reader.IsDBNull(4) ? null : reader.GetInt32(4)));
        }

        return results;
    }

    public async Task<Dictionary<string, BatteryReading>> GetLatestReadingsMapAsync(
        CancellationToken cancellationToken = default)
    {
        var map = new Dictionary<string, BatteryReading>(StringComparer.OrdinalIgnoreCase);

        await using var conn = new SqliteConnection(_connectionString);
        await conn.OpenAsync(cancellationToken).ConfigureAwait(false);

        await using var cmd = conn.CreateCommand();
        cmd.CommandText = """
            SELECT b.device_id, b.timestamp_utc, b.battery_percent, b.charging_state, b.voltage_mv
            FROM battery_logs b
            INNER JOIN (
                SELECT device_id, MAX(id) AS max_id
                FROM battery_logs
                GROUP BY device_id
            ) m ON b.id = m.max_id;
            """;

        await using var reader = await cmd.ExecuteReaderAsync(cancellationToken).ConfigureAwait(false);
        while (await reader.ReadAsync(cancellationToken).ConfigureAwait(false))
        {
            string devId = reader.GetString(0);
            if (!DateTimeOffset.TryParse(reader.GetString(1), CultureInfo.InvariantCulture, DateTimeStyles.RoundtripKind, out var ts))
                continue;

            map[devId] = new BatteryReading(
                devId,
                ts,
                reader.GetInt32(2),
                (ChargingState)reader.GetInt32(3),
                reader.IsDBNull(4) ? null : reader.GetInt32(4));
        }

        return map;
    }

    public async Task ClearAllHistoryAsync(CancellationToken cancellationToken = default)
    {
        await _writeLock.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            await using var conn = new SqliteConnection(_connectionString);
            await conn.OpenAsync(cancellationToken).ConfigureAwait(false);

            await using var cmd = conn.CreateCommand();
            cmd.CommandText = """
                DELETE FROM battery_logs;
                DELETE FROM charge_sessions;
                """;
            await cmd.ExecuteNonQueryAsync(cancellationToken).ConfigureAwait(false);
        }
        finally
        {
            _writeLock.Release();
        }
    }

    public async Task<Dictionary<string, DeviceCustomization>> GetAllCustomizationsAsync(
        CancellationToken cancellationToken = default)
    {
        var map = new Dictionary<string, DeviceCustomization>(StringComparer.OrdinalIgnoreCase);

        await using var conn = new SqliteConnection(_connectionString);
        await conn.OpenAsync(cancellationToken).ConfigureAwait(false);

        await using var cmd = conn.CreateCommand();
        cmd.CommandText = """
            SELECT device_id, custom_name, custom_kind, is_pinned, is_hidden,
                   notifications_enabled, custom_low_threshold, custom_critical_threshold,
                   snooze_until_utc, last_charged_utc
            FROM device_profiles;
            """;

        await using var reader = await cmd.ExecuteReaderAsync(cancellationToken).ConfigureAwait(false);
        while (await reader.ReadAsync(cancellationToken).ConfigureAwait(false))
        {
            string id = reader.GetString(0);
            DateTimeOffset? snooze = null;
            if (!reader.IsDBNull(8) && DateTimeOffset.TryParse(reader.GetString(8), CultureInfo.InvariantCulture, DateTimeStyles.RoundtripKind, out var snz))
                snooze = snz;

            DateTimeOffset? lastCharged = null;
            if (!reader.IsDBNull(9) && DateTimeOffset.TryParse(reader.GetString(9), CultureInfo.InvariantCulture, DateTimeStyles.RoundtripKind, out var lc))
                lastCharged = lc;

            map[id] = new DeviceCustomization
            {
                DeviceId = id,
                CustomName = reader.IsDBNull(1) ? null : reader.GetString(1),
                CustomKind = reader.IsDBNull(2) ? null : (DeviceKind)reader.GetInt32(2),
                IsPinned = reader.GetInt32(3) != 0,
                IsHidden = reader.GetInt32(4) != 0,
                NotificationsEnabled = reader.GetInt32(5) != 0,
                CustomLowThreshold = reader.IsDBNull(6) ? null : reader.GetInt32(6),
                CustomCriticalThreshold = reader.IsDBNull(7) ? null : reader.GetInt32(7),
                SnoozeUntilUtc = snooze,
                LastChargedUtc = lastCharged
            };
        }

        return map;
    }

    public async Task SaveCustomizationAsync(
        DeviceCustomization c,
        CancellationToken cancellationToken = default)
    {
        await _writeLock.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            await using var conn = new SqliteConnection(_connectionString);
            await conn.OpenAsync(cancellationToken).ConfigureAwait(false);

            await using var cmd = conn.CreateCommand();
            cmd.CommandText = """
                INSERT INTO device_profiles (
                    device_id, custom_name, custom_kind, is_pinned, is_hidden,
                    notifications_enabled, custom_low_threshold, custom_critical_threshold,
                    snooze_until_utc, last_charged_utc
                ) VALUES (
                    $id, $name, $kind, $pinned, $hidden,
                    $notif, $low, $crit,
                    $snooze, $charged
                )
                ON CONFLICT(device_id) DO UPDATE SET
                    custom_name = excluded.custom_name,
                    custom_kind = excluded.custom_kind,
                    is_pinned = excluded.is_pinned,
                    is_hidden = excluded.is_hidden,
                    notifications_enabled = excluded.notifications_enabled,
                    custom_low_threshold = excluded.custom_low_threshold,
                    custom_critical_threshold = excluded.custom_critical_threshold,
                    snooze_until_utc = excluded.snooze_until_utc,
                    last_charged_utc = COALESCE(excluded.last_charged_utc, device_profiles.last_charged_utc);
                """;
            cmd.Parameters.AddWithValue("$id", c.DeviceId);
            cmd.Parameters.AddWithValue("$name", (object?)c.CustomName ?? DBNull.Value);
            cmd.Parameters.AddWithValue("$kind", c.CustomKind.HasValue ? (int)c.CustomKind.Value : DBNull.Value);
            cmd.Parameters.AddWithValue("$pinned", c.IsPinned ? 1 : 0);
            cmd.Parameters.AddWithValue("$hidden", c.IsHidden ? 1 : 0);
            cmd.Parameters.AddWithValue("$notif", c.NotificationsEnabled ? 1 : 0);
            cmd.Parameters.AddWithValue("$low", (object?)c.CustomLowThreshold ?? DBNull.Value);
            cmd.Parameters.AddWithValue("$crit", (object?)c.CustomCriticalThreshold ?? DBNull.Value);
            cmd.Parameters.AddWithValue("$snooze", c.SnoozeUntilUtc.HasValue ? c.SnoozeUntilUtc.Value.ToString("O") : DBNull.Value);
            cmd.Parameters.AddWithValue("$charged", c.LastChargedUtc.HasValue ? c.LastChargedUtc.Value.ToString("O") : DBNull.Value);

            await cmd.ExecuteNonQueryAsync(cancellationToken).ConfigureAwait(false);
        }
        finally
        {
            _writeLock.Release();
        }
    }

    public async Task PruneOldLogsAsync(int retainDays = 30, CancellationToken cancellationToken = default)
    {
        DateTimeOffset cutoff = DateTimeOffset.UtcNow.AddDays(-retainDays);

        await _writeLock.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            await using var conn = new SqliteConnection(_connectionString);
            await conn.OpenAsync(cancellationToken).ConfigureAwait(false);

            await using var cmd = conn.CreateCommand();
            cmd.CommandText = "DELETE FROM battery_logs WHERE timestamp_utc < $cutoff;";
            cmd.Parameters.AddWithValue("$cutoff", cutoff.ToString("O"));
            await cmd.ExecuteNonQueryAsync(cancellationToken).ConfigureAwait(false);
        }
        finally
        {
            _writeLock.Release();
        }
    }

    public async Task ExportHistoryCsvAsync(string deviceId, string filePath, CancellationToken cancellationToken = default)
    {
        var logs = await GetHistoryAsync(deviceId, TimeSpan.FromDays(365), cancellationToken).ConfigureAwait(false);
        var sb = new StringBuilder();
        sb.AppendLine("TimestampUtc,DeviceId,BatteryPercent,ChargingState,VoltageMillivolts");
        foreach (var r in logs)
        {
            sb.Append(r.TimestampUtc.ToString("O")).Append(',')
              .Append('"').Append(r.DeviceId.Replace("\"", "\"\"")).Append('"').Append(',')
              .Append(r.BatteryPercent).Append(',')
              .Append(r.ChargingState).Append(',')
              .Append(r.VoltageMillivolts?.ToString(CultureInfo.InvariantCulture) ?? string.Empty)
              .AppendLine();
        }

        await File.WriteAllTextAsync(filePath, sb.ToString(), Encoding.UTF8, cancellationToken).ConfigureAwait(false);
    }
}

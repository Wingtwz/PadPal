using System.Diagnostics;
using System.IO.Pipes;
using System.Security.Principal;

namespace PadPal;

// Only compiled into the console test. Bind to the exact child on a fresh test-only pipe.
internal sealed partial class AgentClient
{
    private AgentClient(NamedPipeClientStream connection)
    {
        pipe = connection;
        pid = Environment.ProcessId;
        service = true;
    }

    internal static async Task CheckEditorHandoff()
    {
        using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(8));
        var stop = timeout.Token;
        foreach (bool sameProcess in new[] { true, false })
        {
            string name = $"PadPal.Test.{Guid.NewGuid():N}";
            using var server = new NamedPipeServerStream(name, PipeDirection.InOut, 1,
                PipeTransmissionMode.Byte, PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly);
            using var connection = new NamedPipeClientStream(".", name, PipeDirection.InOut, PipeOptions.Asynchronous);
            var waiting = server.WaitForConnectionAsync(stop);
            await connection.ConnectAsync(stop);
            await waiting;
            using var client = new AgentClient(connection);
            var opening = client.OpenEditor(stop);
            string instance = Guid.NewGuid().ToString("N");
            int child = sameProcess ? Environment.ProcessId : Environment.ProcessId + 1;
            foreach (string op in new[] { "Hello", "OpenEditor" })
            {
                byte[] prefix = new byte[4];
                await server.ReadExactlyAsync(prefix, stop);
                byte[] body = new byte[BitConverter.ToInt32(prefix)];
                await server.ReadExactlyAsync(body, stop);
                using var request = System.Text.Json.JsonDocument.Parse(body);
                if (request.RootElement.GetProperty("op").GetString() != op) throw new InvalidDataException(op);
                var response = System.Text.Json.JsonSerializer.SerializeToUtf8Bytes(new
                {
                    version = Version, id = request.RootElement.GetProperty("id").GetInt32(), instance,
                    revision = 0, pid = Environment.ProcessId, agent = "test", sdl = "test", mode = "service",
                    result = "OK", managedEditor = true, editor = true, apply = false, profileFallback = true, data = child
                });
                await server.WriteAsync(BitConverter.GetBytes(response.Length), stop);
                await server.WriteAsync(response, stop);
            }
            if (await opening == sameProcess)
                throw new InvalidDataException($"Incorrect editor handoff for PID {child} (self: {sameProcess}).");
        }
    }

    internal AgentClient(Process child, string nonce)
    {
        service = false;
        pipe = new NamedPipeClientStream(".", $"PadPal.Test.{nonce}.{child.SessionId}",
            PipeAccessRights.ReadData | PipeAccessRights.WriteData | PipeAccessRights.Synchronize,
            PipeOptions.Asynchronous, TokenImpersonationLevel.Identification, HandleInheritability.None);
        try
        {
            pipe.Connect(2000);
            if (!GetNamedPipeServerProcessId(pipe.SafePipeHandle, out pid) || child.HasExited || pid != child.Id)
                throw new UnauthorizedAccessException();
        }
        catch { pipe.Dispose(); throw; }
    }
}

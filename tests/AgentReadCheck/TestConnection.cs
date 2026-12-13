using System.Diagnostics;
using System.IO.Pipes;
using System.Security.Principal;

namespace DesktopController;

// Only compiled into the console test. Bind to the exact child on a fresh test-only pipe.
internal sealed partial class AgentClient
{
    internal AgentClient(Process child, string nonce)
    {
        service = false;
        pipe = new NamedPipeClientStream(".", $"DesktopController.Test.{nonce}.{child.SessionId}",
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

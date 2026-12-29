using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;

namespace Techne.Loom.Common.TaskTracking.Runtime;

/// <summary>Versioned caller-buffer adapter for the shared Rust Lua 5.4 engine.</summary>
public static class LuaScriptEngineNative
{
    private const string LibraryName = "techne_loom_script_engine";
    private const int ErrorCapacity = 16 * 1024;
    private const int JsonOutputCapacity = 1024 * 1024;

    public static bool Compile(string source)
    {
        ArgumentNullException.ThrowIfNull(source);
        EnsureAbiVersion();
        var sourceBytes = Encoding.UTF8.GetBytes(source);
        var error = new byte[ErrorCapacity];
        var status = NativeMethods.Compile(sourceBytes, (nuint)sourceBytes.Length, error, (nuint)error.Length, out var errorLength);
        EnsureStatus(status, error, errorLength);
        return true;
    }

    public static bool Compile(string source, ContextFieldCatalog catalog)
    {
        ArgumentNullException.ThrowIfNull(source);
        ArgumentNullException.ThrowIfNull(catalog);
        EnsureAbiVersion();
        var sourceBytes = Encoding.UTF8.GetBytes(source);
        var catalogBytes = CatalogBytes(catalog);
        var error = new byte[ErrorCapacity];
        var status = NativeMethods.CompileContext(sourceBytes, (nuint)sourceBytes.Length,
            catalogBytes, (nuint)catalogBytes.Length, error, (nuint)error.Length, out var length);
        EnsureStatus(status, error, length);
        return true;
    }

    private static byte[] CatalogBytes(ContextFieldCatalog catalog) =>
        JsonSerializer.SerializeToUtf8Bytes(catalog.Fields.Values.Select(static field => new
        {
            path = field.Path,
            type = field.Type,
            nullable = field.Nullable,
            itemType = field.ItemType,
            valueType = field.ValueType,
        }));

    public static bool EvaluatePredicate(
        string source,
        ContextFieldCatalog catalog,
        ExpressionRuntimeContext context,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(source);
        ArgumentNullException.ThrowIfNull(catalog);
        ArgumentNullException.ThrowIfNull(context);
        EnsureAbiVersion();

        var sourceBytes = Encoding.UTF8.GetBytes(source);
        var catalogBytes = CatalogBytes(catalog);
        var contextBytes = Encoding.UTF8.GetBytes(context.SerializeForLua());
        var error = new byte[ErrorCapacity];
        var cancellationFlag = Marshal.AllocHGlobal(1);
        if (cancellationFlag == 0)
        {
            throw new OutOfMemoryException("Could not allocate the Lua cancellation flag.");
        }

        try
        {
            var flagHandle = cancellationFlag;
            EnsureStatus(NativeMethods.InitializeCancelFlag(flagHandle), [], 0);
            using var registration = cancellationToken.Register(
                static state => _ = NativeMethods.RequestCancel((nint)state!),
                flagHandle);
            var status = NativeMethods.EvaluateContextCancellable(
                sourceBytes,
                (nuint)sourceBytes.Length,
                catalogBytes,
                (nuint)catalogBytes.Length,
                contextBytes,
                (nuint)contextBytes.Length,
                flagHandle,
                out var result,
                error,
                (nuint)error.Length,
                out var errorLength);
            try
            {
                EnsureStatus(status, error, errorLength);
            }
            catch (InvalidOperationException exception) when (cancellationToken.IsCancellationRequested)
            {
                throw new OperationCanceledException("Lua predicate evaluation was cancelled.", exception, cancellationToken);
            }

            cancellationToken.ThrowIfCancellationRequested();
            return result == 1;
        }
        finally
        {
            Marshal.FreeHGlobal(cancellationFlag);
        }
    }

    /// <summary>Evaluates an authoring chunk and returns explicit Loom object/array/null values as JSON.</summary>
    public static string EvaluateJson(
        string source,
        ContextFieldCatalog catalog,
        ExpressionRuntimeContext context,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(source);
        ArgumentNullException.ThrowIfNull(catalog);
        ArgumentNullException.ThrowIfNull(context);
        EnsureAbiVersion();

        var sourceBytes = Encoding.UTF8.GetBytes(source);
        var catalogBytes = CatalogBytes(catalog);
        var contextBytes = Encoding.UTF8.GetBytes(context.SerializeForLua());
        var output = new byte[JsonOutputCapacity];
        var error = new byte[ErrorCapacity];
        var cancellationFlag = Marshal.AllocHGlobal(1);
        if (cancellationFlag == 0)
        {
            throw new OutOfMemoryException("Could not allocate the Lua cancellation flag.");
        }

        try
        {
            EnsureStatus(NativeMethods.InitializeCancelFlag(cancellationFlag), [], 0);
            using var registration = cancellationToken.Register(
                static state => _ = NativeMethods.RequestCancel((nint)state!),
                cancellationFlag);
            var status = NativeMethods.EvaluateContextJsonCancellable(
                sourceBytes,
                (nuint)sourceBytes.Length,
                catalogBytes,
                (nuint)catalogBytes.Length,
                contextBytes,
                (nuint)contextBytes.Length,
                cancellationFlag,
                output,
                (nuint)output.Length,
                out var outputLength,
                error,
                (nuint)error.Length,
                out var errorLength);
            try
            {
                EnsureStatus(status, error, errorLength);
            }
            catch (InvalidOperationException exception) when (cancellationToken.IsCancellationRequested)
            {
                throw new OperationCanceledException("Lua authoring evaluation was cancelled.", exception, cancellationToken);
            }
            cancellationToken.ThrowIfCancellationRequested();
            if (outputLength > (nuint)output.Length)
            {
                throw new InvalidOperationException("LOOM.LUA.ABI.OUTPUT_LENGTH_INVALID: engine returned an invalid output length.");
            }
            return Encoding.UTF8.GetString(output, 0, (int)outputLength);
        }
        finally
        {
            Marshal.FreeHGlobal(cancellationFlag);
        }
    }

    /// <summary>Evaluates authoring source with copied structured JSON model arguments.</summary>
    public static string EvaluateAuthoringJson(
        string source,
        object inputs,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(source);
        ArgumentNullException.ThrowIfNull(inputs);
        EnsureAbiVersion();

        var sourceBytes = Encoding.UTF8.GetBytes(source);
        var inputBytes = Encoding.UTF8.GetBytes(JsonSerializer.Serialize(
            inputs,
            WorkflowJsonSerializer.CreateDefaultOptions(indented: false)));
        var output = new byte[JsonOutputCapacity];
        var error = new byte[ErrorCapacity];
        var cancellationFlag = Marshal.AllocHGlobal(1);
        if (cancellationFlag == 0)
        {
            throw new OutOfMemoryException("Could not allocate the Lua cancellation flag.");
        }

        try
        {
            EnsureStatus(NativeMethods.InitializeCancelFlag(cancellationFlag), [], 0);
            using var registration = cancellationToken.Register(
                static state => _ = NativeMethods.RequestCancel((nint)state!),
                cancellationFlag);
            var status = NativeMethods.EvaluateAuthoringJsonCancellable(
                sourceBytes,
                (nuint)sourceBytes.Length,
                inputBytes,
                (nuint)inputBytes.Length,
                cancellationFlag,
                output,
                (nuint)output.Length,
                out var outputLength,
                error,
                (nuint)error.Length,
                out var errorLength);
            try
            {
                EnsureStatus(status, error, errorLength);
            }
            catch (InvalidOperationException exception) when (cancellationToken.IsCancellationRequested)
            {
                throw new OperationCanceledException("Lua authoring evaluation was cancelled.", exception, cancellationToken);
            }
            cancellationToken.ThrowIfCancellationRequested();
            if (outputLength > (nuint)output.Length)
            {
                throw new InvalidOperationException("LOOM.LUA.ABI.OUTPUT_LENGTH_INVALID: engine returned an invalid output length.");
            }
            return Encoding.UTF8.GetString(output, 0, (int)outputLength);
        }
        finally
        {
            Marshal.FreeHGlobal(cancellationFlag);
        }
    }

    private static void EnsureStatus(int status, byte[] errorBuffer, nuint errorLength)
    {
        if (status == 0)
        {
            return;
        }

        var byteCount = (int)Math.Min((nuint)errorBuffer.Length, errorLength);
        var message = Encoding.UTF8.GetString(errorBuffer, 0, byteCount);
        if (string.IsNullOrWhiteSpace(message))
        {
            message = $"LOOM.LUA.ABI.ERROR: native engine returned status {status}.";
        }
        throw new InvalidOperationException(message);
    }

    internal static byte[] ReadWorkflowOutputCatalog()
        => ReadCatalog(NativeMethods.WorkflowOutputCatalog, 4096);

    internal static byte[] ReadWorkflowPolicyCatalog()
        => ReadCatalog(NativeMethods.WorkflowPolicyCatalog, 65536);

    private delegate int CatalogReader(byte[] output, nuint capacity, out nuint length);

    private static byte[] ReadCatalog(CatalogReader read, int capacity)
    {
        EnsureAbiVersion();
        var output = new byte[capacity];
        var status = read(output, (nuint)output.Length, out var length);
        if (status != 0 || length == 0 || length > (nuint)output.Length)
        {
            throw new InvalidOperationException($"Invalid workflow output ABI v1 response (status {status}, length {length}).");
        }
        return output[..(int)length];
    }

    private static void EnsureAbiVersion()
    {
        if (NativeMethods.AbiVersion() != 1)
        {
            throw new InvalidOperationException("LOOM.LUA.ABI.VERSION_MISMATCH: expected ABI v1.");
        }
    }

    private static class NativeMethods
    {
        [DllImport(LibraryName, EntryPoint = "loom_lua_abi_version", CallingConvention = CallingConvention.Cdecl)]
        internal static extern uint AbiVersion();

        [DllImport(LibraryName, EntryPoint = "loom_workflow_output_catalog_v1", CallingConvention = CallingConvention.Cdecl)]
        internal static extern int WorkflowOutputCatalog([Out] byte[] output, nuint capacity, out nuint length);

        [DllImport(LibraryName, EntryPoint = "loom_workflow_policy_catalog_v1", CallingConvention = CallingConvention.Cdecl)]
        internal static extern int WorkflowPolicyCatalog([Out] byte[] output, nuint capacity, out nuint length);

        [DllImport(LibraryName, EntryPoint = "loom_lua_compile_context_v1", CallingConvention = CallingConvention.Cdecl)]
        internal static extern int CompileContext(
            [In] byte[] source, nuint sourceLength,
            [In] byte[] catalog, nuint catalogLength,
            [Out] byte[] error, nuint errorCapacity, out nuint errorLength);

        [DllImport(LibraryName, EntryPoint = "loom_lua_compile_v1", CallingConvention = CallingConvention.Cdecl)]
        internal static extern int Compile(
            [In] byte[] source,
            nuint sourceLength,
            [Out] byte[] error,
            nuint errorCapacity,
            out nuint errorLength);

        [DllImport(LibraryName, EntryPoint = "loom_lua_cancel_flag_init_v1", CallingConvention = CallingConvention.Cdecl)]
        internal static extern int InitializeCancelFlag(nint flag);

        [DllImport(LibraryName, EntryPoint = "loom_lua_cancel_flag_request_v1", CallingConvention = CallingConvention.Cdecl)]
        internal static extern int RequestCancel(nint flag);

        [DllImport(LibraryName, EntryPoint = "loom_lua_eval_context_cancellable_v1", CallingConvention = CallingConvention.Cdecl)]
        internal static extern int EvaluateContextCancellable(
            [In] byte[] source,
            nuint sourceLength,
            [In] byte[] catalog,
            nuint catalogLength,
            [In] byte[] context,
            nuint contextLength,
            nint cancelFlag,
            out byte result,
            [Out] byte[] error,
            nuint errorCapacity,
            out nuint errorLength);

        [DllImport(LibraryName, EntryPoint = "loom_lua_eval_context_json_cancellable_v1", CallingConvention = CallingConvention.Cdecl)]
        internal static extern int EvaluateContextJsonCancellable(
            [In] byte[] source,
            nuint sourceLength,
            [In] byte[] catalog,
            nuint catalogLength,
            [In] byte[] context,
            nuint contextLength,
            nint cancelFlag,
            [Out] byte[] output,
            nuint outputCapacity,
            out nuint outputLength,
            [Out] byte[] error,
            nuint errorCapacity,
            out nuint errorLength);

        [DllImport(LibraryName, EntryPoint = "loom_lua_eval_authoring_json_cancellable_v1", CallingConvention = CallingConvention.Cdecl)]
        internal static extern int EvaluateAuthoringJsonCancellable(
            [In] byte[] source,
            nuint sourceLength,
            [In] byte[] inputs,
            nuint inputsLength,
            nint cancelFlag,
            [Out] byte[] output,
            nuint outputCapacity,
            out nuint outputLength,
            [Out] byte[] error,
            nuint errorCapacity,
            out nuint errorLength);
    }
}

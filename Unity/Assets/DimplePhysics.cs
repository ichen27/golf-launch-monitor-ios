#if UNITY_EDITOR_OSX || UNITY_STANDALONE_OSX || (UNITY_IOS && !UNITY_EDITOR)
using System;
using System.Runtime.InteropServices;
using UnityEngine;

namespace SwingScope
{
    // The built-in JavaScriptCore VM runs only the bundled, offline gameplay solver.
    // Unity calls synchronously from the main thread. No camera or session data cross.
    static class DimplePhysics
    {
#if UNITY_IOS && !UNITY_EDITOR
        const string Framework = "__Internal";
#else
        const string Framework = "/System/Library/Frameworks/JavaScriptCore.framework/JavaScriptCore";
#endif

        [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
        delegate IntPtr Callback(IntPtr ctx, IntPtr fn, IntPtr self, UIntPtr count, IntPtr args, IntPtr error);
        [DllImport(Framework)] static extern IntPtr JSGlobalContextCreate(IntPtr globalClass);
        [DllImport(Framework)] static extern void JSGlobalContextRelease(IntPtr ctx);
        [DllImport(Framework)] static extern IntPtr JSStringCreateWithUTF8CString(string text);
        [DllImport(Framework)] static extern void JSStringRelease(IntPtr text);
        [DllImport(Framework)] static extern IntPtr JSEvaluateScript(IntPtr ctx, IntPtr script,
            IntPtr self, IntPtr source, int line, out IntPtr error);
        [DllImport(Framework)] static extern IntPtr JSObjectMakeFunctionWithCallback(IntPtr ctx,
            IntPtr name, Callback callback);
        [DllImport(Framework)] static extern IntPtr JSObjectCallAsFunction(IntPtr ctx, IntPtr fn,
            IntPtr self, UIntPtr count, [In] IntPtr[] args, out IntPtr error);
        [DllImport(Framework)] static extern IntPtr JSValueMakeString(IntPtr ctx, IntPtr text);
        [DllImport(Framework)] static extern IntPtr JSValueMakeNumber(IntPtr ctx, double value);
        [DllImport(Framework)] static extern double JSValueToNumber(IntPtr ctx, IntPtr value, IntPtr error);
        [DllImport(Framework)] static extern void JSValueProtect(IntPtr ctx, IntPtr value);
        [DllImport(Framework)] static extern void JSValueUnprotect(IntPtr ctx, IntPtr value);
        [DllImport(Framework)] static extern UIntPtr JSObjectGetTypedArrayByteLength(IntPtr ctx,
            IntPtr value, out IntPtr error);
        [DllImport(Framework)] static extern IntPtr JSObjectGetTypedArrayBytesPtr(IntPtr ctx,
            IntPtr value, out IntPtr error);

        static readonly Callback sample = Sample;
        static IntPtr context, launch, query;
        static Func<Vector2, float> height;
        static Func<Vector2, string> surface;
        static Exception terrainError;

        [AOT.MonoPInvokeCallback(typeof(Callback))]
        static IntPtr Sample(IntPtr ctx, IntPtr fn, IntPtr self, UIntPtr count, IntPtr args, IntPtr error)
        {
            // Two numeric arguments request height. A third requests the lie.
            try
            {
                var n = count.ToUInt32();
                if (n != 2 && n != 3) throw new ArgumentException("Expected a terrain point.");
                var point = new Vector2(
                    (float)JSValueToNumber(ctx, Marshal.ReadIntPtr(args), IntPtr.Zero),
                    (float)JSValueToNumber(ctx, Marshal.ReadIntPtr(args, IntPtr.Size), IntPtr.Zero));
                if (n == 2) return JSValueMakeNumber(ctx, height(point));
                var text = JSStringCreateWithUTF8CString(surface(point));
                try { return JSValueMakeString(ctx, text); }
                finally { JSStringRelease(text); }
            }
            catch (Exception e)
            {
                // Managed exceptions must never unwind through JavaScriptCore.
                terrainError = e;
                var failure = JSValueMakeNumber(ctx, double.NaN);
                if (error != IntPtr.Zero) Marshal.WriteIntPtr(error, failure);
                return failure;
            }
        }

        static void Load(string source)
        {
            context = JSGlobalContextCreate(IntPtr.Zero);
            if (context == IntPtr.Zero) throw new InvalidOperationException("Cannot start JavaScriptCore.");
            var text = JSStringCreateWithUTF8CString(source + "\n;UnityPhysics.launch");
            try
            {
                launch = JSEvaluateScript(context, text, IntPtr.Zero, IntPtr.Zero, 1, out var error);
                if (error != IntPtr.Zero || launch == IntPtr.Zero)
                    throw new InvalidOperationException("Cannot load DimplePhysics.txt.");
                query = JSObjectMakeFunctionWithCallback(context, IntPtr.Zero, sample);
                JSValueProtect(context, query);
            }
            catch
            {
                Release();
                throw;
            }
            finally { JSStringRelease(text); }
        }

        static void Release()
        {
            if (context == IntPtr.Zero) return;
            if (query != IntPtr.Zero) JSValueUnprotect(context, query);
            JSGlobalContextRelease(context);
            context = launch = query = IntPtr.Zero;
        }

        // Coordinate and weather inputs are passed as numbers, never executed as source.
        internal static double[] Solve(Func<Vector2, float> elevation, Func<Vector2, string> lie,
                                       params double[] input)
        {
            if (height != null) throw new InvalidOperationException("Nested golf simulation.");
            if (context == IntPtr.Zero)
            {
                var asset = Resources.Load<TextAsset>("DimplePhysics");
                if (asset == null) throw new InvalidOperationException("Missing DimplePhysics.txt.");
                Load(asset.text);
                Application.quitting += Release;
#if UNITY_EDITOR
                UnityEditor.AssemblyReloadEvents.beforeAssemblyReload += Release;
#endif
            }
            var args = new IntPtr[input.Length + 1];
            args[0] = elevation == null && lie == null ? JSValueMakeNumber(context, 0) : query;
            for (int i = 0; i < input.Length; i++) args[i + 1] = JSValueMakeNumber(context, input[i]);
            height = elevation;
            surface = lie;
            try
            {
                var result = JSObjectCallAsFunction(context, launch, IntPtr.Zero, (UIntPtr)args.Length,
                                                    args, out var error);
                if (terrainError != null || error != IntPtr.Zero || result == IntPtr.Zero)
                    throw new InvalidOperationException("Shared flight simulation failed.", terrainError);
                JSValueProtect(context, result);
                try
                {
                    // [impact, carry, total, peak, X, Y, Z, ...] as one Float64Array.
                    ulong size = JSObjectGetTypedArrayByteLength(context, result, out error).ToUInt64();
                    if (error != IntPtr.Zero || size < 80 || size > 1024 * 1024 || size % 24 != 8)
                        throw new InvalidOperationException("Invalid shared trajectory length.");
                    var values = new double[size / 8];
                    var bytes = JSObjectGetTypedArrayBytesPtr(context, result, out error);
                    if (error != IntPtr.Zero || bytes == IntPtr.Zero)
                        throw new InvalidOperationException("Missing shared trajectory.");
                    Marshal.Copy(bytes, values, 0, values.Length);
                    if (values[0] < 1 || values[0] >= (values.Length - 4) / 3 ||
                        Array.Exists(values, v => double.IsNaN(v) || double.IsInfinity(v)))
                        throw new InvalidOperationException("Invalid shared trajectory.");
                    return values;
                }
                finally { JSValueUnprotect(context, result); }
            }
            finally
            {
                height = null;
                surface = null;
                terrainError = null;
            }
        }
    }
}
#endif

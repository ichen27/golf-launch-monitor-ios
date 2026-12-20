# Sourced only for the Linux audit. Compile test-only stand-ins for unavailable
# Apple frameworks and link the objects statically into the temporary tool.
strike_modules=$(mktemp -d)
trap 'rm -rf "$strike_modules"' EXIT
flags+=(-I "$strike_modules")
for module in simd Accelerate JavaScriptCore; do
  swiftc -O -parse-as-library -module-name "$module" -emit-object -emit-module \
    -emit-module-path "$strike_modules/$module.swiftmodule" \
    "iOS/Tools/portable/$module.swift" -o "$strike_modules/$module.o"
  flags+=("$strike_modules/$module.o")
done

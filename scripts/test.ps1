param([string]$Compiler)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location -LiteralPath $root
try {
    if (-not $Compiler) {
        cargo build --locked --workspace
        if ($LASTEXITCODE -ne 0) { throw 'Compiler build failed.' }
        $Compiler = if ($IsWindows) { 'target/debug/axc.exe' } else { 'target/debug/axc' }
    }
    $Compiler = (Resolve-Path -LiteralPath $Compiler).Path
    $directory = Join-Path $root 'target/e2e'
    New-Item -ItemType Directory -Force -Path $directory | Out-Null
    $suffix = if ($IsWindows) { '.exe' } else { '' }

    function Assert-Program([string]$Name, [string]$Fixture, [string[]]$Expected, [string]$InputLine) {
        $source = Join-Path $directory "$Name.ax"
        $binary = Join-Path $directory "$Name$suffix"
        Copy-Item -LiteralPath $Fixture -Destination $source
        & $Compiler $source
        if ($LASTEXITCODE -ne 0) { throw "Compilation failed for $Name." }
        $actual = if ($InputLine) { $InputLine | & $binary } else { & $binary }
        if ($LASTEXITCODE -ne 0) { throw "Execution failed for $Name." }
        if (($actual -join [char]10) -cne ($Expected -join [char]10)) {
            throw "Output mismatch for $Name. Expected $($Expected -join ' | '). Actual $($actual -join ' | ')."
        }
    }

    function Assert-Diagnostic([string]$Name, [string]$Code, [string]$Expected) {
        $source = Join-Path $directory "$Name.ax"
        Set-Content -LiteralPath $source -Value $Code -Encoding utf8
        $diagnostic = & $Compiler $source 2>&1 | Out-String
        if ($LASTEXITCODE -eq 0 -or -not $diagnostic.Contains($Expected) -or
            $diagnostic -notmatch '(?m)^\s*-->' -or $diagnostic -notmatch '(?m)^\s*\|\s*\^') {
            throw "Expected diagnostic for $Name. Actual: $diagnostic"
        }
    }

    Assert-Program 'tour' 'examples/main.ax' @(
        'integer=-3, real=0.75'
        'point={ x: 3, y: 4, label: null }, length=5.00'
        'label is null: true'
        'squares=[1, 4, 9]'
        'Debug: ready'
        'large=123456789012345678901234567897, fraction=17636684144620811271604938270'
        'decimal=0.142857142857, sin(0)=0'
        'caught: array index is out of range'
    )
    Assert-Program 'control' 'tests/control.ax' @(
        'blue'
        'control=55:8:9:null:-1'
        'copy=[1, 2, 3], mutated=[8, 2, 3], returns=7/16'
        'short=false/true'
        'array loops=17'
        'unbounded=[2, 3, 4, 2, 4, 6, 0, -2, -4, 7]'
        'range boundary=2:-128'
        'range step must be nonzero'
        'kept fault: division by zero'
        'caught without a binding'
        'continued after catch'
        'global write kept'
        'nested=ok'
        'delayed=11:13'
        'inferred array=[11, 13]'
    )
    Assert-Program 'numeric' 'tests/numeric.ax' @(
        'native=-128:0:-1:0:0.75:0.75:7:546142:1.5:1.625:-170141183460469231731687303715884105728'
        'exact=2/3:1:100000000000000000000000000000000000000000000:1/8:512'
        'first=0.333333'
        'binary=0.3333333333333333333333333'
        'rounded=0.667'
        'after=0.666666'
        'wide-real=1.000000000000000000000000000000001'
        'raw \n text'
        'mixed comparisons=true:true:false:true:true'
        'mixed integers=18446744073709551614:3000000007:6148914691:340282366920938463463374607431768211456:false'
        'mixed precision=false:true:7.5:100000000000000000007:29/4:true'
        'mixed assignment=9'
        'native edges=-9223372036854775808:0:-1:0'
        'native division error=division by zero'
        'native shift error=invalid shift count'
        'nullable argument=4:null'
    )
    Assert-Program 'input' 'tests/input.ax' @('Age: Size for 31:  => 31, 1.25, 3.00') '31 1.25 3'
    Assert-Program 'aggregate' 'tests/aggregate.ax' @(
        'Counter(13): true, fill={ mark: "", n: 0 }'
        'fixed=2, sine=0'
        'arrays=7:3:5:0:0'
        'comprehension=[1, 4, 9, 16, 25, 36, 49, 64, 81, 100]:[11, 9]:[]:100'
        'comprehension fill=[0, 0, 4]'
        'comprehension large=4096:4096'
        'comprehension filtered=[12, 6]'
        'comprehension nested=21:[[23, 21], [93, 91]]:[1, "yes", false]'
        'goto=7'
        'fio=true: hello'
    )

    Assert-Program 'pointer' 'tests/pointer.ax' @(
        'scalar=10:15:true:true'
        'casts=25:true'
        'bytes=25'
        'field=100:10'
        'field again=105'
        'array=2:true'
        'values=[10, 41, 42]:[10, 20, 30]'
        'index=45'
        'pointer array=true'
        'null checked'
        'cast multiplication=6'
    )

    $outputSource = Join-Path $directory "output-source$suffix"
    $outputCode = 'println("custom output ready")'
    Set-Content -LiteralPath $outputSource -Value $outputCode -Encoding utf8
    $relativeOutput = 'target/e2e/custom output/tools/smoke.bin'
    & $Compiler $outputSource -o $relativeOutput
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath "$relativeOutput$suffix" -PathType Leaf)) {
        throw 'Relative output path or automatic executable suffix failed.'
    }
    $actual = & (Resolve-Path -LiteralPath "$relativeOutput$suffix").Path
    if ($LASTEXITCODE -ne 0 -or $actual -cne 'custom output ready') {
        throw 'Could not run the program at its custom output path.'
    }

    if ($IsWindows) {
        $crtOutput = Join-Path $directory 'static-crt.exe'
        & $Compiler 'tests/numeric.ax' --static-crt -o $crtOutput
        if ($LASTEXITCODE -ne 0) { throw 'Static CRT compilation failed.' }
        $staticResult = & $crtOutput
        if ($LASTEXITCODE -ne 0 -or ($staticResult -join [char]10) -cne ((& (Join-Path $directory 'numeric.exe')) -join [char]10)) {
            throw 'Static and dynamic CRT output differs.'
        }
    }

    $explicitName = if ($IsWindows) { 'explicit.EXE' } else { 'explicit' }
    $explicitOutput = Join-Path $directory $explicitName
    & $Compiler $outputSource --output $explicitOutput
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $explicitOutput -PathType Leaf)) {
        throw 'Absolute output path or existing executable suffix failed.'
    }

    $collision = & $Compiler $outputSource -o (Join-Path $directory 'output-source') 2>&1 | Out-String
    if ($LASTEXITCODE -eq 0 -or -not $collision.Contains('the output path resolves to the source file') -or
        (Get-Content -LiteralPath $outputSource) -cne $outputCode) {
        throw 'An output path pointing to the source was not rejected.'
    }

    $standaloneDirectory = Join-Path $directory 'without-runtime'
    New-Item -ItemType Directory -Force -Path $standaloneDirectory | Out-Null
    $standaloneCompiler = Join-Path $standaloneDirectory "axc$suffix"
    Copy-Item -LiteralPath $Compiler -Destination $standaloneCompiler
    $standaloneSource = Join-Path $standaloneDirectory 'runtime-free.ax'
    Set-Content -LiteralPath $standaloneSource -Encoding utf8 -Value 'def dormant()
    println("unreachable")
end def
def main()
    loop
        break
    end loop
    ()
    println("unreachable")
end def'
    $runtimeDirectory = $env:AXC_RUNTIME_DIR
    try {
        $env:AXC_RUNTIME_DIR = $null
        & $standaloneCompiler $standaloneSource
        if ($LASTEXITCODE -ne 0) { throw 'Runtime-free compilation required the runtime archive.' }
        $unexpectedOutput = & (Join-Path $standaloneDirectory "runtime-free$suffix")
        if ($LASTEXITCODE -ne 0 -or $unexpectedOutput) { throw 'Runtime-free control flow failed.' }

        $deadSource = Join-Path $standaloneDirectory 'dead-code.ax'
        Set-Content -LiteralPath $deadSource -Encoding utf8 -Value 'var int base = -7
var int _unused = base * 5
val str _dead_text = "never emitted"
if false
    println("unreachable {1 / 0}")
end if'
        & $standaloneCompiler $deadSource -O2
        if ($LASTEXITCODE -ne 0) { throw 'Dead code pulled in the runtime archive.' }
        $unexpectedOutput = & (Join-Path $standaloneDirectory "dead-code$suffix")
        if ($LASTEXITCODE -ne 0 -or $unexpectedOutput) { throw 'Unreachable code ran.' }

        if ($IsWindows -and [Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture -eq 'X64') {
            $smallSource = Join-Path $standaloneDirectory 'literal-output.ax'
            Set-Content -LiteralPath $smallSource -Encoding utf8 -Value 'def emit()
    print("Hi ")
    println("你好 🙂")
end def
def main()
    emit()
    println("{{}}")
end def'
            & $standaloneCompiler $smallSource -O0
            if ($LASTEXITCODE -ne 0) { throw 'Literal output required the general runtime archive.' }
            $smallBinary = Get-Item -LiteralPath (Join-Path $standaloneDirectory 'literal-output.exe')
            if ($smallBinary.Length -gt 16KB) { throw 'Literal output linked unnecessary startup code.' }
            $start = [Diagnostics.ProcessStartInfo]::new($smallBinary.FullName)
            $start.UseShellExecute = $false
            $start.RedirectStandardOutput = $true
            $start.StandardOutputEncoding = [Text.Encoding]::UTF8
            $process = [Diagnostics.Process]::Start($start)
            try {
                $actual = $process.StandardOutput.ReadToEnd()
                $process.WaitForExit()
                $expected = "Hi 你好 🙂" + [char]10 + '{}' + [char]10
                if ($process.ExitCode -ne 0 -or $actual -cne $expected) {
                    throw 'Redirected literal output did not preserve UTF-8 and newlines.'
                }
            } finally {
                $process.Dispose()
            }
        }
    } finally {
        $env:AXC_RUNTIME_DIR = $runtimeDirectory
    }

    Assert-Diagnostic 'mixed_nonnumeric' ('i32 a = 4', 'val b = "five"', 'println("{a + b}")' -join [char]10) 'mixed types i32 and str'
    Assert-Diagnostic 'move' ('var a = "text"', 'val mv b = a', 'println("{a}")' -join [char]10) 'a was moved'
    Assert-Diagnostic 'no_precision' 'Decimal x = 1/3' 'Decimal requires a preceding prec'
    Assert-Diagnostic 'real_context' 'var n = 3.0 / 4.0' 'needs an expected result type'
    Assert-Diagnostic 'partial_return_group' ('def int answer()', '    (2 + 3) ** 2', 'end def' -join [char]10) 'can finish without returning a value'
    Assert-Diagnostic 'bad_end' ('if true', '    println("hi")', '    end if' -join [char]10) 'must align'
    Assert-Diagnostic 'backward_goto' ('@start', 'println("hi")', 'goto start' -join [char]10) 'only jump downward'
    Assert-Diagnostic 'uninitialized' ('goto ready', 'var x = 1', '@ready', 'println("{x}")' -join [char]10) 'may be uninitialized after goto'
    Assert-Diagnostic 'delayed_read' ('var value', 'println("{value}")' -join [char]10) 'may be read before it is assigned'
    Assert-Diagnostic 'delayed_partial_branch' ('var i32 value', 'if true', '    value = 1', 'end if', 'println("{value}")' -join [char]10) 'may be read before it is assigned'
    Assert-Diagnostic 'delayed_compound' ('var i32 value', 'value += 1' -join [char]10) 'may be read before it is assigned'
    Assert-Diagnostic 'inferred_type_conflict' ('var value', 'if true', '    value = 1', 'else', '    value = "one"', 'end if' -join [char]10) 'cannot convert str to i32'
    Assert-Diagnostic 'const_shadow' ('fin value = 1', 'if true', '    var value = 2', 'end if' -join [char]10) 'cannot shadow fin'
    $userType = 'struct User
    str name
    opt str email
end struct
'
    Assert-Diagnostic 'missing_field' ($userType + 'var a = { name: "A" }
println("{a.email}")') 'optional field email'
    Assert-Diagnostic 'different_array_shapes' ($userType + 'var User list[] = [{ name: "A" }, { name: "B", email: null }]') 'identical optional field presence'
    Assert-Diagnostic 'generic_failure' 'tparam T
def T combine(T x, T y)
    (x - y)
end def
println("{combine("a", "b")}")' 'while instantiating combine'
    Assert-Diagnostic 'unbounded_comprehension' 'var _values = {n in range [0,) | n}' 'array comprehensions require a finite range'
    Assert-Diagnostic 'comprehension_scope' 'var _values = {n in range [0, 1] | n}
println("{n}")' 'unknown variable n'
    Assert-Diagnostic 'comprehension_filter_type' 'var _values = {n in (1, 2) if n | n}' 'expected bool'

    Assert-Diagnostic 'safe_dereference' ('var i32 n = 1', 'var p = &n', 'println("{*p}")' -join [char]10) 'requires an unsafe block'
    Assert-Diagnostic 'safe_offset' ('var i32 n = 1', 'var p = &n', 'var _q = p + 1' -join [char]10) 'requires an unsafe block'
    Assert-Diagnostic 'safe_pointer_cast' ('var i32 n = 1', 'var p = &n', 'var _q = p as usize' -join [char]10) 'requires an unsafe block'
    Assert-Diagnostic 'readonly_address' ('val i32 n = 1', 'var _p = &n' -join [char]10) 'writable address of immutable'
    Assert-Diagnostic 'temporary_address' ('var i32 n = 1', 'var _p = &(n + 1)' -join [char]10) 'address needs a variable'
    Assert-Diagnostic 'absent_address' 'struct Item
    opt i32 value
end struct
var Item item = {}
var _p = &item.value' 'optional field value'
    Assert-Diagnostic 'unsafe_does_not_escape' 'var i32 n = 1
var p = &n
unsafe
    *p = 2
end unsafe
*p = 3' 'requires an unsafe block'

    Write-Output '6 native programs, 26 compiler diagnostics, and output path, runtime-free, literal output, and dead-code checks passed.'
} finally {
    Pop-Location
}


param([string]$Compiler, [string]$Interpreter)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location -LiteralPath $root
try {
    if (-not $Compiler) {
        cargo build --locked --workspace
        if ($LASTEXITCODE -ne 0) { throw 'Compiler build failed.' }
        $Compiler = if ($IsWindows) { 'target/debug/axc.exe' } else { 'target/debug/axc' }
        if (-not $Interpreter) {
            $Interpreter = if ($IsWindows) { 'target/debug/axtra.exe' } else { 'target/debug/axtra' }
        }
    }
    $Compiler = (Resolve-Path -LiteralPath $Compiler).Path
    if ($Interpreter) { $Interpreter = (Resolve-Path -LiteralPath $Interpreter).Path }
    $relativeDirectory = 'target/build/e2e'
    $directory = Join-Path $root $relativeDirectory
    New-Item -ItemType Directory -Force -Path $directory | Out-Null
    $suffix = if ($IsWindows) { '.exe' } else { '' }

    function Assert-Program([string]$Name, [string]$Fixture, [string[]]$Expected, [string]$InputLine, [string[]]$ProgramArgs = @()) {
        $source = Join-Path $directory "$Name.ax"
        $binary = Join-Path $directory "$Name$suffix"
        Copy-Item -LiteralPath $Fixture -Destination $source
        & $Compiler $source
        if ($LASTEXITCODE -ne 0) { throw "Compilation failed for $Name." }
        Push-Location -LiteralPath $directory
        try {
            $actual = if ($InputLine) { $InputLine | & $binary @ProgramArgs } else { & $binary @ProgramArgs }
            if ($LASTEXITCODE -ne 0) { throw "Execution failed for $Name. Output: $($actual -join ' | ')" }
            if ($Interpreter) {
                $interpreted = if ($InputLine) { $InputLine | & $Interpreter $source @ProgramArgs } else { & $Interpreter $source @ProgramArgs }
                if ($LASTEXITCODE -ne 0 -or ($interpreted -join [char]10) -cne ($Expected -join [char]10)) {
                    throw "Interpreter failed for $Name. Expected $($Expected -join ' || '). Actual $($interpreted -join ' || ')."
                }
            }
        } finally {
            Pop-Location
        }
        if (($actual -join [char]10) -cne ($Expected -join [char]10)) {
            throw "Output mismatch for $Name. Expected $($Expected -join ' || '). Actual $($actual -join ' || ')."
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
        if ($Interpreter) {
            $interpreted = & $Interpreter $source 2>&1 | Out-String
            if ($LASTEXITCODE -eq 0 -or ($interpreted -creplace '^axtra:', 'axc:') -cne $diagnostic) {
                throw "Interpreter diagnostic differs for $Name. Actual: $interpreted"
            }
        }
    }

    $warningSource = Join-Path $directory 'unused-bindings.ax'
    @'
def int compute(int unused_parameter, int _quiet_parameter)
    val unused_local = 1
    val _readable = 9
    println("{_readable}")
    (42)
end def

val _quiet_result = compute(1, 2)
'@ | Set-Content -LiteralPath $warningSource -Encoding utf8
    $compilerWarnings = & $Compiler $warningSource --check 2>&1 | Out-String
    if ($LASTEXITCODE -ne 0 -or
        [regex]::Matches($compilerWarnings, '(?m)^warning:').Count -ne 2 -or
        !$compilerWarnings.Contains('unused parameter unused_parameter') -or
        !$compilerWarnings.Contains('unused variable unused_local') -or
        !$compilerWarnings.Contains('rename it to _unused_local')) {
        throw "Unexpected compiler warnings for unused bindings. Actual: $compilerWarnings"
    }
    $shortCheck = & $Compiler $warningSource -c 2>&1 | Out-String
    if ($LASTEXITCODE -ne 0 -or $shortCheck -cne $compilerWarnings) {
        throw "Compiler -c differs from --check. Actual: $shortCheck"
    }
    if ($Interpreter) {
        $interpreterWarnings = & $Interpreter $warningSource 2>&1 | Out-String
        if ($LASTEXITCODE -ne 0 -or
            [regex]::Matches($interpreterWarnings, '(?m)^warning:').Count -ne 2 -or
            !$interpreterWarnings.Contains('unused parameter unused_parameter') -or
            !$interpreterWarnings.Contains('unused variable unused_local') -or
            $interpreterWarnings -notmatch '(?m)^9\r?$') {
            throw "Unexpected interpreter result for unused bindings. Actual: $interpreterWarnings"
        }
    }

    $textFixture = Join-Path $directory 'text-patterns-fixture.ax'
    @'
def str greet(str name, str greeting = "Hello", str punctuation = "!")
    (greeting + ", " + name + punctuation)
end def

assert(greet("Ada") == "Hello, Ada!")
assert(greet(punctuation = "?", name = "Ada") == "Hello, Ada?")
assert(join(find("ABCC", A and B or C), "|") == "")
assert(join(find("ABCC", (A and B) or C), "|") == "C|C")
assert(find("1234-56-78, 9999-99-99", (1..9) * 4 + "-" + (1..9) * 2 + "-" + (1..9) * 2, reverse = true)[0] == "9999-99-99")
assert(replace("ab ab", "a" before "b", "X", all = false) == "Xb ab")
assert(replace("ab ab", "b" after "a", "X") == "aX aX")
assert(find("hello1world2world", "hello" + any(lazy) + "world", false)[0] == "hello1world")
assert(find("hello1world2world", "hello" + any(greedy) + "world", false)[0] == "hello1world2world")
assert(replace("ab", "", "_") == "_a_b_")
assert(contains("\u4E2D", 0xD6 in gb18030[0]))
assert(contains("\u4E7A", 0xE7 in unicode))
assert(contains("\uE7", 0xA7 in utf-8[1]))
assert(not contains("\uE7", 0xA7 in utf-8[2]))
println("text patterns OK")
'@ | Set-Content -LiteralPath $textFixture -Encoding utf8
    Assert-Program 'text-patterns' $textFixture @('text patterns OK')

    $jumpFixture = Join-Path $directory 'jump-blocks-fixture.ax'
    @'
def int answer()
    var int result
    goto set_result
    start set_result
        result = 42
    end set_result
    (result)
end def

start untouched
    println("unreachable")
end untouched

var total = 0
if total == 0
    goto add_value
end if
total = 100
start add_value
    total += 7
    goto resumed
    total = 200
end add_value
@resumed
println("{total}:{answer()}")
'@ | Set-Content -LiteralPath $jumpFixture -Encoding utf8
    Assert-Program 'jump-blocks' $jumpFixture @('7:42')

    $threePartFixture = Join-Path $directory 'three-part-for-fixture.ax'
    @'
var sum = 0
for int i = 1 || i <= 100 || i++
    sum += i
end for

var powers = 0
for int i = 1 || i <= 256 || i *= 2
    powers += i
end for

val i = 100
var digits = 0
for int i = 0 || i < 5 || i++
    i += 1
    if i == 3
        skip
    end if
    digits = digits * 10 + i
end for

var bits = 0
for mask = 1 | 2 || (mask | 2) < 8 || mask <<= 1
    bits += mask
end for

var updates = 0
for j = 1 || j < 1 || updates++
    assert(false)
end for
for j = 1 || j < 2 || updates++
    break
end for
println("{sum}:{powers}:{i}:{digits}:{bits}:{updates}")
'@ | Set-Content -LiteralPath $threePartFixture -Encoding utf8
    Assert-Program 'three-part-for' $threePartFixture @('5050:511:100:15:9:0')

    $freeStepFixture = Join-Path $directory 'for-free-step-fixture.ax'
    @'
def int successor(int current)
    (current + 3)
end def

var positions = 0
for i = 1 || i < 10 || i = successor(i)
    positions += i
end for

var active = true
for _ = 0 || active || println("ran the step")
    active = false
end for

var visits = 0
for j = 1 || j < 5 || break
    visits += 1
end for

var total = 0
for k = 1 || k <= 5 || ...
    if k < 3
        k += 2
        skip
    else
        k++
    end if
    total += k
end for

var reads = 0
for n = 1 || n < 3 || val _snapshot = n
    reads += n
    n++
end for
println("{positions}:{visits}:{total}:{reads}")
'@ | Set-Content -LiteralPath $freeStepFixture -Encoding utf8
    Assert-Program 'for-free-step' $freeStepFixture @('ran the step', '12:1:13:3')

    $lengthFixture = Join-Path $directory 'length-and-multidimensional-fixture.ax'
    @'
def bool keep_growing(str value)
    (len(value) < 4)
end def

for str word = "a" || keep_growing(word) || word += "a"
    println("{word}")
end for
for phase = "cold" || phase != "done" || phase = "done"
    println("{phase}")
end for

var series = 0
for (left, right, tag) = (1, 2, "") || left <= 8 and len(tag) <= 5 || (left, right, tag) = (right, left + right, tag + "*")
    series = series * 10 + left
end for
assert(series == 12358)

val str message = "山🙂"
assert(len(message) == 2 and len("山🙂") == 2)
assert(len("e\u0301") == 2 and len("") == 0)
val mixed[] = [message, [1, 2, 3], 5]
assert(len(mixed[0]) == 2 and len(mixed[1]) == 3)
try
    val _invalid = len(mixed[2])
    assert(false)
except ValueError
end try

var int[3][2] prefix
var int suffix[3][2]
var int[2] split[3]
prefix[2][1] = 6
suffix[2][1] = 7
split[2][1] = 8
assert(prefix[0][1] == 0 and suffix[1][1] == 0 and split[1][0] == 0)
assert(len(prefix) == 3 and len(prefix[0]) == 2 and len(suffix) == suffix.len())
assert(prefix[2][1] == 6 and suffix[2][1] == 7 and split[2][1] == 8)
var int[][2] growing
growing[3] = [3, 4]
growing[1][1] = 9
assert(len(growing) == 4 and growing[0][1] == 0 and growing[2][1] == 0 and growing[1][1] == 9)

def int last(int grid[3][2])
    (grid[2][1])
end def
assert(last(prefix) == 6)
val int[][] uneven = [[1], [2, 3, 4]]
val cube = [[[1, 2], [3, 4]], [[5, 6], [7, 8]]]
var int[2][3][4] volume
var int tensor[2][3][4][5]
volume[1][2][3] = 31
tensor[1][2][3][4] = 47
assert(volume[1][2][3] == 31 and volume[0][2][3] == 0)
assert(tensor[1][2][3][4] == 47 and tensor[1][0][3][4] == 0)
assert(len(volume) == 2 and len(volume[0]) == 3 and len(volume[0][0]) == 4)
assert(len(tensor[0][0][0]) == 5)
assert(len([]) == 0 and len(uneven[0]) == 1 and len(uneven[1]) == 3)
assert(cube[1][0][1] == 6 and len(cube[1][0]) == 2)
println("length and dimensions OK")
'@ | Set-Content -LiteralPath $lengthFixture -Encoding utf8
    Assert-Program 'length-and-multidimensional' $lengthFixture @('a', 'aa', 'aaa', 'cold', 'length and dimensions OK')
    $freeFixture = Join-Path $directory 'free-array-fixture.ax'
    @'
def discard(mv int items[])
    assert(items[0] == 10)
    free(items)
end def

var int scores[2]
scores[0] = 10
scores[1] = 20
val backup = scores
free(scores)
assert(backup[0] == 10 and backup[1] == 20)

val original = [10, 30]
val mv replacement = original
discard(replacement)

var int board[2][3]
board[1][2] = 7
val second_board = board
free(board)
assert(second_board[1][2] == 7)

for i in range [0, 5)
    var int scratch[2]
    scratch[0] = i
    assert(scratch[0] == i)
    free(scratch)
end for
println("free OK")
'@ | Set-Content -LiteralPath $freeFixture -Encoding utf8
    Assert-Program 'free-array' $freeFixture @('free OK')
    Assert-Diagnostic 'free_twice' ('var int scores[2]', 'free(scores)', 'free(scores)' -join [char]10) 'scores was freed'
    Assert-Diagnostic 'free_then_read' ('var int scores[2]', 'free(scores)', 'println("{scores[0]}")' -join [char]10) 'scores was freed'
    Assert-Diagnostic 'free_then_write' ('var int scores[2]', 'free(scores)', 'scores[0] = 2' -join [char]10) 'scores was freed'
    Assert-Diagnostic 'free_conditional' ('var int scores[2]', 'if true', '    free(scores)', 'end if', 'println("{len(scores)}")' -join [char]10) 'scores was freed'
    Assert-Diagnostic 'free_then_skip' ('var int scores[2]', 'while true', '    if scores[0] == 0', '        free(scores)', '        skip', '    end if', 'end while' -join [char]10) 'loop may use scores after freeing it'
    Assert-Diagnostic 'free_then_read_from_macro' ('var int scores[2]', 'macro discard()', '    free(scores)', 'end macro', 'discard()', 'println("{len(scores)}")' -join [char]10) 'scores was freed'
    Assert-Diagnostic 'free_scalar' ('val score = 1', 'free(score)' -join [char]10) 'free expects an array variable'
    Assert-Diagnostic 'free_temporary' 'free([1, 2])' 'free expects an array variable'
    Assert-Diagnostic 'free_borrowed' ('def discard(int items[])', '    free(items)', 'end def' -join [char]10) 'cannot free borrowed array parameter items'
    Assert-Diagnostic 'duplicate_named_argument' 'find("abc", "abc", false, all = true)' 'parameter all was supplied more than once'
    Assert-Diagnostic 'unknown_pattern_encoding' 'val _p = 0x80 in unknown-encoding' 'unknown encoding unknown-encoding'
    Assert-Diagnostic 'invalid_parameter_default' ('def greet(str name = true)', 'end def' -join [char]10) 'cannot convert bool to str'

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
        'range boundary=2:127'
        'range step must be nonzero'
        'kept fault: division by zero'
        'caught without a binding'
        'continued after catch'
        'global write kept'
        'nested=ok'
        'delayed=11:13'
        'inferred array=[11, 13]'
    )
    $divisionFixture = Join-Path $directory 'inferred-real-division-fixture.ax'
    @'
val quotient = 771.56 / 120.56
val r32 left = 3.0
val r32 right = 4.0
val narrow = left / right
val integer = 3 / 4
val real converted = 3 / 4
val after_division = (3 / 4) as r64
val before_division = (3 as r64) / 4
val real nested = (1 + 2) / (2 + 2)
val u8 numerator = 3
val i64 denominator = 4
val real mixed = numerator / denominator
val real mixed_literal = 3 / 4.0
val d64 fixed_decimal = 3 / 4
prec 12
val Decimal decimal = 3 / 4
val Fraction fraction = 3 / 4
def real return_quotient()
    (3 / 4)
end def
def real keep(real value)
    (value)
end def
assert(nested == 0 and mixed == 0 and fixed_decimal == 0 and decimal == 0 and fraction == 0)
assert(return_quotient() == 0 and keep(3 / 4) == 0 and mixed_literal == 0.75)
val narrowed_literal = 256 as u8
val widened_result = (1.000000000000000000000000000000001 + 0.0) as r128
val widened_literal = 1.000000000000000000000000000000001 as r128
val r128 precise_literal = 1.000000000000000000000000000000001
val r128 precise_division = 1.000000000000000000000000000000001 / 1.0
assert(widened_result == 1 and widened_literal == widened_result and precise_literal > widened_literal)
assert(precise_division == precise_literal)
println("{after_division}:{before_division}:{narrowed_literal}")
println("{quotient:.6r}")
println("{narrow}:{integer}:{converted}")
'@ | Set-Content -LiteralPath $divisionFixture -Encoding utf8
    Assert-Program 'inferred-real-division' $divisionFixture @('0:0.75:0', '6.399801', '0.75:0:0')
    $floatFixture = Join-Path $directory 'float-display-fixture.ax'
    @'
val r32 low = 0.1 + 0.2
val r64 normal = 0.1 + 0.2
val r128 wide = 0.1 + 0.2
val r128 simple = 0.1
prec 34
val Decimal exact = 0.1 + 0.2
println("{low}:{normal}:{wide}:{simple}:{exact}")
println("{low:.1r}:{normal:.1r}:{wide:.1r}:{exact:.1r}")
assert(format("{simple}") == "0.1")
assert(simple as str == "0.1")
'@ | Set-Content -LiteralPath $floatFixture -Encoding utf8
    Assert-Program 'float-display' $floatFixture @(
        '0.3:0.30000000000000004:0.30000000000000000000000000000000004:0.1:0.3'
        '0.3:0.3:0.3:0.3'
    )
    $fixedFixture = Join-Path $directory 'checked-and-decimal-fixture.ax'
    @'
val u8 top = 255
assert(wrap(top + 1) == 0)
assert(wrap(256) == 256)
try
    var u8 count = top
    count++
    assert(false)
except OverflowError
end try

val i8 least = -128
try
    val _must_throw = -least
    assert(false)
except ArithmeticError
end try
assert(wrap(-least) == least)
assert(wrap(least / -1) == least)
try
    val _left = top << 1
    assert(false)
except OverflowError
end try
try
    val _power = top ** 2
    assert(false)
except OverflowError
end try

val d8 short = 0.1
val d16 narrow = 0.9
val d32 medium = 0.12 * 0.34
val d64 large = 0.1 + 0.2
val d128 huge = 0.30000000000000000000000000000000004
assert(large == 0.3d64)
assert(short + 0.2d8 == 0.3d8)
val d16 divisor = 0.11
val quotient = narrow / divisor
val d8 eight = 8
val half = eight ** -1
val Integer exponent = -1
assert((eight ** exponent) == half)
val irrational = 2d32 ** 0.5
assert(irrational > 1.414 and irrational < 1.415)
assert((34 as d16) == 34d16)
assert(("0.0034" as d32) == 0.0034d32)
assert((1.7d16 as i32) == 1)
assert((0.125d16 as r64) == 0.125)
assert((narrow % divisor) == 0.02d16)
try
    val _alignment = 13d8 - 0.3d8
    assert(false)
except OverflowError
end try
try
    val _division = 1d16 / 0d16
    assert(false)
except DivisionByZero
end try
println("{large}:{medium}:{quotient}:{half}:{huge}")
'@ | Set-Content -LiteralPath $fixedFixture -Encoding utf8
    Assert-Program 'checked-and-decimal' $fixedFixture @('0.3:0.0408:8.181:0.125:0.30000000000000000000000000000000004')
    Assert-Diagnostic 'checked_literal' 'val u8 _value = 256' 'integer literal 256 overflows u8'
    $wideSuffixFixture = Join-Path $directory 'wide-suffix-fixture.ax'
    @'
val wide = 1.1r128
val u128 unsigned = 340282366920938463463374607431768211455u128
val i128 signed = -170141183460469231731687303715884105728i128
assert(0xFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFu128 == unsigned)
assert(1.000000000000000000000000000000001r128 > 1.0r128)
println("{2u128}:{2i128}:{wide}")
println("{unsigned}:{signed}")
'@ | Set-Content -LiteralPath $wideSuffixFixture -Encoding utf8
    Assert-Program 'wide-suffix' $wideSuffixFixture @(
        '2:2:1.1'
        '340282366920938463463374607431768211455:-170141183460469231731687303715884105728'
    )
    Assert-Diagnostic 'wide_suffix_overflow' 'val _value = 340282366920938463463374607431768211456u128' 'overflows u128'
    Assert-Diagnostic 'wide_suffix_mismatch' 'val _value = 1.1i128' 'does not match its type suffix'
    $widthFixture = Join-Path $directory 'numeric-width-fixture.ax'
    @'
def int(256) combine(int(256) a, int(256) b)
    (a + b)
end def

val int(7) minimum = -64
val int(7) maximum = 63
val uint(24) mask = 0xFFFFFF
val uint(256) one = 1
val int(256) large = 340282366920938463463374607431768211456
val int(256)[] items = [large, combine(large, 1)]
val dec(96) exact = 0.1 + 0.2
val dec(256) third = 1.0 / 3
val dec(256) lower = 0.33
val dec(96) product = exact * 10
val int(32) old = 42i32
val uint(64) previous = 7u64
val dec(128) existing = 1.25d128
assert(one << 255 > mask and wrap(one << 256) == 0)
assert(~mask == 0 and wrap(mask + 1) == 0 and wrap(maximum + 1) == minimum)
assert((large as uint(256)) == large and (large as dec(256)) as int(256) == large)
assert(items[1] == large + 1 and items[0] / (2 as int(256)) == 170141183460469231731687303715884105728)
assert(product == 3 and third > lower and existing == 1.25d128)
val (quotient, remainder) = divmod((17 as int(24)), (5 as int(24)))
assert(quotient == 3 and remainder == 2)
val uint(129) draw = randint(range (5, 7))
assert(draw == 6)
var int(9) sum = 0
for int(9) item in range [1, 3]
    sum += item
end for
try
    val _overflow = maximum + 1
    assert(false)
except OverflowError
    println("checked")
end try
println("{items[1]}:{exact}:{third:.4r}:{old}:{previous}:{sum}")
'@ | Set-Content -LiteralPath $widthFixture -Encoding utf8
    Assert-Program 'numeric-width' $widthFixture @(
        'checked'
        '340282366920938463463374607431768211457:0.3:0.3333:42:7:6'
    )
    Assert-Diagnostic 'numeric_width_zero' 'val int(0) _value = 0' 'numeric bit width must be in 1..=65536'
    Assert-Diagnostic 'numeric_width_overflow' 'val uint(7) _value = 128' 'overflows uint(7)'
    Assert-Program 'numeric' 'tests/numeric.ax' @(
        'native=-128:0:-1:0:0:0.75:7:546142:1.5:1.625:-170141183460469231731687303715884105728'
        'exact=2/3:1:100000000000000000000000000000000000000000000:1/8:512'
        'first=0.333333'
        'binary=0.3333333333333333333333333'
        'rounded=0.667'
        'after=0.666666'
        'wide-real=1.000000000000000000000000000000001'
        'raw \n text'
        'dotted radix=2730.6875'
        'mixed comparisons=true:true:false:true:true'
        'mixed integers=18446744073709551614:3000000007:6148914691:340282366920938463463374607431768211456:false'
        'mixed precision=false:true:7.5:100000000000000000007:29/4:true'
        'mixed assignment=9'
        'native edges=-9223372036854775808:0:-1:0'
        'native division error=division by zero'
        'native shift error=invalid shift count'
        'nullable argument=4:null'
        'native power=39:36893488147419103233:1'
        'native power error=negative exponent for a fixed-width integer'
        'quad=-2.625:-1.25:27.5625:true:true'
        'quad division caught'
        'integer power=-125:-1/125:0'
        'decimal quotient and remainder=3.75:1.5:-1.5:1.5'
        'decimal mixed radix=0.4125:5/16'
        'decimal even=1.2:1.4:0'
        'decimal terminating=0.125'
        'decimal zero caught'
    )
    Assert-Program 'input' 'tests/input.ax' @('Age: Size for 31:  => 31, 1.25, 3.00') '31 1.25 3'
    Assert-Program 'println' 'tests/println.ax' @('first', '', 'last')
    if ($Interpreter) {
        $bytecode = Join-Path $directory 'println-short.axb'
        & $Interpreter -e (Join-Path $directory 'println.ax') -o $bytecode
        if ($LASTEXITCODE -ne 0) { throw 'Interpreter -e failed.' }
        $bytecodeOutput = & $Interpreter -b $bytecode
        if ($LASTEXITCODE -ne 0 -or ($bytecodeOutput -join [char]10) -cne "first$([char]10)$([char]10)last") {
            throw "Interpreter -b produced unexpected output: $bytecodeOutput"
        }
    }
    Assert-Program 'format' 'tests/format.ax' @('raw {unknown_name} {{}}', '{value}=12')
    Assert-Program 'output' 'tests/output.ax' @('line 界🙂', 'AB', 'CB', 'tail')
    if ($IsWindows) {
        Assert-Program 'system' 'tests/system-windows.ax' @('os', 'system API')
    } elseif ($IsLinux) {
        Assert-Program 'system' 'tests/system-linux.ax' @('os', 'system API')
    } elseif ($IsMacOS) {
        Assert-Program 'system' 'tests/system-macos.ax' @('os', 'system API')
    }
    if ($IsWindows -or $IsLinux -or $IsMacOS) {
        Assert-Program 'system-target' 'tests/system-target.ax' @('system target')
    }
    Assert-Program 'boolean' 'tests/boolean.ax' @('true:false:false:true') 'True FALSE'
    Assert-Program 'boolean-cli-true' 'tests/boolean.ax' @('true:false:false:true', 'enabled=true') 'True FALSE' -ProgramArgs @('--enabled=TRUE')
    Assert-Program 'boolean-cli-false' 'tests/boolean.ax' @('true:false:false:true', 'enabled=false') 'True FALSE' -ProgramArgs @('--enabled', 'False')
    Assert-Program 'boolean-cli-default' 'tests/boolean.ax' @('true:false:false:true', 'enabled=false') 'True FALSE' -ProgramArgs @('--')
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

    Assert-Program 'multi' 'tests/multi.ax' @(
        'literal=hello:5:true'
        'simultaneous=12:32'
        'swap=32:12'
        'call=hello:2:true:2'
        'array swap=3:1'
        'divmod=-3:-2:2:5/3:-3:-1.5'
        'divmod zero'
        'unchanged on failure=32:12'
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

    Assert-Program 'cli' 'tests/cli.ax' @(
        'process=a b.txt:explicit output.txt:a b.out:true:255:-42:true:7:a b.txt'
        'copy=null, item=31'
        'names=2:0:0:1:2:404:Ada:Red'
        'shadow=6:0'
        'assertion caught'
    ) -ProgramArgs @('a b.txt','-o','explicit output.txt','--max-count=255','-d','-42','-v')

    $cli = Join-Path $directory "cli$suffix"
    $noArguments = & $cli
    if ($LASTEXITCODE -ne 0 -or $noArguments -cne 'no arguments') {
        throw 'CLI parsing did not return null without process arguments.'
    }
    $helpText = & $cli --help
    if ($LASTEXITCODE -ne 0 -or $helpText[0] -cne 'Usage: cli <input> [options]') {
        throw 'CLI help failed without a positional argument.'
    }
    $joinedHelp = $helpText -join [char]10
    foreach ($option in '-o, --output', '--max-count', '--item-31', '-d, --delta', '-v, --verbose', '-h, --help') {
        if (-not $joinedHelp.Contains($option)) { throw "Missing CLI help for $option." }
    }
    $shortHelp = & $cli -h
    if ($LASTEXITCODE -ne 0 -or ($shortHelp -join [char]10) -cne $joinedHelp) {
        throw 'Short CLI help differs from --help.'
    }
    $positionalHelp = & $cli '--' '--help'
    if ($LASTEXITCODE -ne 0 -or $positionalHelp[0] -cnotlike 'process=--help:--help.out:*') {
        throw 'CLI help after -- was not interpreted as an input path.'
    }

    $missing = & $cli --verbose 2>&1 | Out-String
    if ($LASTEXITCODE -eq 0 -or $missing -notmatch 'ArgumentError: missing required argument input') {
        throw "Missing CLI argument diagnostic failed: $missing"
    }
    $outOfRange = & $cli 'file.txt' '--max-count=256' 2>&1 | Out-String
    if ($LASTEXITCODE -eq 0 -or $outOfRange -notmatch 'ArgumentError: invalid value for max_count: "256"') {
        throw "CLI option range diagnostic failed: $outOfRange"
    }

    $groupedCliFixture = Join-Path $directory 'grouped-cli-fixture.ax'
    @'
args Options
    argument input
        type str
    end argument
    flag verbose
        short "v"
    end flag
    flag help
        short "h"
    end flag
    option output
        type str
        short "o"
    end option
    option count
        type int
        short "n"
    end option
end args

try
    val parsed = parse_args(config = Options)
    if parsed.help
        println("manual help, verbose={parsed.verbose}")
    else
        println("{parsed.verbose}:{parsed.output}:{parsed.count}:{parsed.input}")
    end if
except ArgumentError as error
    println("{error}")
end try
'@ | Set-Content -LiteralPath $groupedCliFixture -Encoding utf8
    Assert-Program 'grouped-cli-help' $groupedCliFixture @('manual help, verbose=true') -ProgramArgs @('-vh')
    Assert-Program 'grouped-cli-value' $groupedCliFixture @('true:résumé.bin:-5:-vh') -ProgramArgs @('-vorésumé.bin', '-n', '-5', '--', '-vh')
    Assert-Program 'grouped-cli-equals' $groupedCliFixture @('true:result.bin:-5:file') -ProgramArgs @('-vo=result.bin', '-n-5', 'file')
    Assert-Program 'grouped-cli-next-value' $groupedCliFixture @('true:result.bin:-5:file') -ProgramArgs @('-vo', 'result.bin', '-n=-5', 'file')
    Assert-Program 'grouped-cli-duplicate' $groupedCliFixture @('option -v was supplied more than once') -ProgramArgs @('-vv')
    Assert-Program 'grouped-cli-duplicate-long' $groupedCliFixture @('option --verbose was supplied more than once') -ProgramArgs @('-v', '--verbose')
    Assert-Program 'grouped-cli-unknown' $groupedCliFixture @('unknown option -z') -ProgramArgs @('-vz')
    Assert-Program 'grouped-cli-missing' $groupedCliFixture @('option -o needs a value') -ProgramArgs @('-vo', '-h')
    Assert-Program 'grouped-cli-flag-value' $groupedCliFixture @('flag -h does not take a value') -ProgramArgs @('-vh=1')

    Assert-Program 'stdlib' 'tests/stdlib.ax' @(
        'duration seconds'
        'math and layout'
        'file and streams'
        'tcp and udp'
        'process and environment'
        'worker fault'
        'threads and sync'
    )

    $mathFixture = Join-Path $directory 'math-domains-fixture.ax'
    @'
use std.math.linalg.determinant as matrix_determinant

val p("x") = std.math.expr("x^2 - 4")
val e("x", "y") = expr("x + y - 3")
val f("x", "y") = expr("x - y - 1")
val polynomial("x") = expr("1/2*x^3 - 3*x^2 + 2x - 1.25")
val scaled = 2 * polynomial + expr("x")
val derivative = diff(scaled)
assert((derivative(2) as Integer) == -7)
assert(format("{polynomial(2)}") == "-21/4")
assert((derivative(2) as str) == "-7" and derivative == expr("3*x^2 - 12*x + 5"))
val common_term_example("x") = expr("x^5 + 2x^4 + 3x^3")
val factored_derivative = diff(common_term_example)
assert(format("{factored_derivative}") == "x^2*(5*x^2 + 8*x + 9)")
assert(factored_derivative == expr("5*x^4 + 8*x^3 + 9*x^2"))
val roots = solve(p)
assert(len(roots) == 2 and diff(p) != null)
val point = std.math.algebra.linear_solve([e, f], ["x", "y"])
assert(point[0] as Integer == 2 and point[1] as Integer == 1)
val matrix = [[1, 2], [3, 4]]
val transposed = transpose(matrix)
assert(matrix_determinant(matrix) as Integer == -2 and transposed[0][1] as Integer == 3)
val domain = condition_to_set(condition("x > 0"), "x")
assert(set_contains(domain, 1) and not set_contains(domain, -1))
val draws = binomial_distribution(5, 0.25)
assert(distribution_mean(draws) as Fraction == (5 as Fraction) / 4)
assert(exact_mean([1, 2, 3]) as Integer == 2)
assert(quaternion_norm([1, 0, 0, 0]) as Integer == 1)
val fit = linear_program([1], [[-1]], [-3], [], [])
assert(fit.status == "optimal" and fit.point[0] as Integer == 3)
assert(sqrtmod(4, 15) == 2 and len(sqrtmod_all(1, 8)) == 4)
assert(multiplicative_order(2, 7) == 3 and discrete_log(3, 13, 17) == 4)
val Integer prime = ((1 as Integer) << 1279) - 1
val factors = std.math.ntheory.factorint(prime * 211)
assert(factors[0].prime == 211 and factors[0].exp == 1 and factors[1].prime == prime)
val u32 narrow = 4294967295
val Integer wide = narrow
val word_factors = factorint(narrow)
assert(len(word_factors) == 5 and word_factors[0].prime == 3 and word_factors[4].prime == 65537)
val i32 negative_word = -2147483648
val signed_factors = factorint(negative_word)
assert(signed_factors[0].prime == -1 and signed_factors[1].prime == 2 and signed_factors[1].exp == 31)
assert(totient(narrow) == totient(wide) and mobius(narrow) == mobius(wide))
assert(divisor_count(narrow) == 32 and divisor_sum(narrow) == divisor_sum(wide))
assert(divisor_sigma(narrow, 2) == divisor_sigma(wide, 2))
assert(primenu(narrow) == 5 and primeomega(narrow) == 5 and liouville(narrow) == -1)
val word_divisors = divisors(narrow)
assert(len(word_divisors) == 32 and word_divisors[0] == 1 and word_divisors[31] == narrow)
assert(is_perfect(28u8) and not is_perfect(0) and not is_perfect(negative_word))
assert(isprime(4294967291u32) and not isprime(narrow) and not isprime(1))
val common = std.math.gcd(42u16, 30u16)
assert(size_of(common) == 2 and common == 6)
val i64 minimum = -9223372036854775808i64
val mixed = gcd(minimum, 24u32)
assert(size_of(mixed) == 8 and mixed == 8)
assert(gcd(340282366920938463463374607431768211455u128, 15u128) == 15)
assert(is_coprime(-7i128, 340282366920938463463374607431768211455u128))
val root = std.math.isqrt(100u8)
assert(size_of(root) == 1 and root == 10 and isqrt(-1) == null)
val combined = gcd_many([30u16, 18u16, 24u16])
assert(size_of(combined) == 2 and combined == 6 and gcd_many([]) == 0)
val bezout = extended_gcd(30u8, 18u8)
assert(size_of(bezout.gcd) == 1 and size_of(bezout.x) == 1)
assert(30 * bezout.x + 18 * bezout.y == bezout.gcd)
val modulo = powmod(3u16, -2, 7u16)
assert(size_of(modulo) == 2 and modulo == 4 and modinv(2u8, 4u8) == null)
assert(powmod(5u128, 2, 340282366920938463463374607431768211297u128) == 25)
val wide_moduli = [170141183460469231731687303715884105746u128, 340282366920938463463374607431768211297u128]
for modulus in wide_moduli
    for exponent in [0u128, 129u128, 340282366920938463463374607431768211455u128]
        assert(powmod(modulus - 2u128, exponent, modulus) == powmod((modulus - 2u128) as Integer, exponent, modulus as Integer))
    end for
    assert(modinv(modulus - 1u128, modulus) == modulus - 1u128)
    assert(powmod(modulus - 1u128, -3, modulus) == modulus - 1u128)
    val wide_bezout = extended_gcd(modulus, modulus - 1u128)
    assert(wide_bezout.gcd == 1 and wide_bezout.x == 1 and wide_bezout.y == -1)
end for
val Integer big = 48
assert(gcd(big, 18) == 6)
try
    val _overflow = std.math.lcm(100u8, 99u8)
    assert(false)
except OverflowError
    assert(lcm(10u8, 5u8) == 10)
end try
val transformed = std.math.discrete.ntt([1, 2, 3, 4], 769)
assert(transformed[0] == 10 and transformed[1] == 643)
val inverted = std.math.discrete.intt(transformed, 769)
assert(inverted[0] == 1 and inverted[3] == 4)
val convolution = std.math.discrete.convolution_ntt([1, 2, 3], [4, 5, 6], 769)
assert(convolution[2] == 28 and convolution[4] == 18)
val u32 small_modulus = 769
val Integer large_modulus = small_modulus
assert(format("{ntt([2, -3, 7], small_modulus)}") == format("{ntt([2, -3, 7], large_modulus)}"))
assert(format("{sqrtmod_all(-1, 65u32)}") == format("{sqrtmod_all(-1, 65 as Integer)}"))
assert(multiplicative_order(3, 17u32) == multiplicative_order(3, 17 as Integer))
assert(discrete_log(4, 8, 14u32) == discrete_log(4, 8, 14 as Integer))
assert(divisor_sigma(360, 2) == 201110)
assert(primenu(360) == 3 and primeomega(360) == 6)
assert(is_perfect(28) and liouville(360) == 1)
assert(imaginary_class_group(-23).order == 3)
val positive("x") = expr("x^2 + 1")
val certificate = prove_sos(positive, ["x"])
assert(certificate.status == "proved")
assert(verify_certificate("sos", certificate.certificate))
val x = [[1], [2], [3], [4], [5]]
val y = [3, 5, 7, 9, 11]
val least = ols(y, x, true)
assert((least.coefficients[0] as i32) == 1 and (least.coefficients[1] as i32) == 2)
assert((least.r_squared as i32) == 1)
val two_exact = expr("sqrt(4)")
assert(format("{exact_mean([two_exact, two_exact])}") == format("{exact_mean([2, 2])}"))
assert(format("{matrix_determinant([[two_exact, 2], [3, 4]])}") == format("{matrix_determinant([[2, 2], [3, 4]])}"))
assert(rank([[1, 2], [2, 4]]) == 1 and permanent([[1, 2], [3, 4]]) as Integer == 10)
val product = matrix_multiply([[1, 2], [3, 4]], [[2], [3]])
assert(product[0][0] as Integer == 8 and product[1][0] as Integer == 18)
assert(markov_is_irreducible([[0, 1], [1, 0]]))
assert(polytope_is_bounded([[1], [-1]], [2, 0]))
val transform = fwht([1, 2, 3, 4])
assert(transform[0] as Integer == 10)
val weighted = wls(y, x, [1, 2, 1, 2, 1], true)
assert((weighted.coefficients[1] as i32) == 2)
assert((simple_linear_regression([1, 2, 3, 4, 5], y).coefficients[1] as i32) == 2)
val binary_fit = logit({i in range [0, 20) | (i >= 7 and i <= 9) or i >= 13}, {i in range [0, 20) | [i / 10]}, true)
assert(binary_fit.converged)
assert(abs(binary_fit.coefficients[0] - -0.8472978603872037) < 0.000000001)
assert(abs(binary_fit.fitted_probabilities[10] - 0.7) < 0.000000001)
val categories = [0, 0, 1, 0, 0, 1, 2, 0, 1, 1, 2, 0, 1, 2, 1, 2, 1, 2, 2, 1, 2, 0, 2, 2]
val multi_fit = mnlogit(categories, {i in range [1, 24] | [i]}, true)
assert(multi_fit.converged)
assert(abs(multi_fit.coefficients[1][1] - 0.2536273262970427) < 0.00000001)
val ordered = [0, 0, 1, 0, 1, 1, 2, 1, 2, 2, 0, 1, 2, 2, 1, 0, 0, 1, 2, 2]
val ordered_fit = ologit(ordered, {i in range [0, 20) | [i]})
assert(ordered_fit.converged)
assert(abs(ordered_fit.thresholds[1] - 1.731650472914306) < 0.0000001)
val times = [4, 7, 2, 9, 12, 5, 15, 3, 11, 8]
val events = [true, true, true, false, true, true, false, true, true, false]
val covariates = [[3], [1], [5], [2], [0], [4], [1], [6], [2], [3]]
val cox = cox_ph(times, events, covariates)
assert(abs(cox.coefficients[0] - 0.8759809887649096) < 0.00000001)
val stratified = cox_ph_stratified(times, events, covariates, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0])
assert(stratified.coefficients[0] == cox.coefficients[0])
assert(std.math.sin(0) == 0 and std.math.stats.mean([1, 3]) == 2)
assert(format("{gamma(3)}") == "2")
assert(format("{gamma(gamma(4))}") == "120")
assert(format("{std.math.special.loggamma(1)} {erfc(0)}") == "0 1")
assert(format("{zeta(-1)}") == "-1/12")
assert(format("{gamma(0.5)}") == "sqrt(pi)")
val gamma_half = gamma(1.5)
assert((gamma_half as str) == "1/2*sqrt(pi)")
assert(format("{gamma(0.25)}") == "Gamma(1/4)")
assert(format("{zeta(1)}") == "inf")
assert((zeta(1) as str) == "inf" and math_ascii(zeta(1)) == "inf")
val half = expr("3/2")
val quarter = expr("-1/4")
val two = expr("2")
val seven_halves = expr("7/2")
assert(format("{gamma(1.5)}") == format("{gamma(half)}"))
assert(format("{gamma(-0.5)} {gamma(-2)} {gamma(1000000)}") == "-2*sqrt(pi) inf Gamma(1000000)")
assert(format("{zeta(2)}") == format("{zeta(two)}"))
assert(format("{zeta(3)}") == "zeta(3)")
assert(format("{loggamma(2)} {loggamma(-2)}") == "0 +inf")
assert(format("{loggamma(3.5)}") == format("{loggamma(seven_halves)}"))
assert(format("{digamma(1.5)}") == format("{digamma(half)}"))
assert(format("{erf(-0.25)} {erfc(-0.25)}") == format("{erf(quarter)} {erfc(quarter)}"))
assert(format("{airyai(0)} {erfi(-0.25)}") == format("{airyai(expr("0"))} {erfi(quarter)}"))
assert(format("{legendre(3, 2)} {bessel_y(-0.5, 0)}") == "17 0")
assert(format("{falling_factorial(3, -1)} {rising_factorial(3, -1)} {double_factorial(5)}") == "1/4 1/2 15")
assert(permutation(5, 3) == 60)
val r64[] trapezoid_x = [3, 4]
val r64[] trapezoid_y = [1, 2]
val Expr[] trapezoid_expr_y = [expr("1"), expr("2")]
assert(trapezoid(trapezoid_y, trapezoid_x) == trapezoid(trapezoid_expr_y, trapezoid_x))
val reciprocal("x") = expr("1/x")
val positive_pole("x") = expr("1/x^2")
val positive_boundary("x") = expr("1/sqrt(x)")
val negative_boundary("x") = expr("ln(x)")
val from_left = "left"
val from_right = "right"
assert(format("{limit(reciprocal, 0)}") == "inf")
assert(format("{limit(reciprocal, 0, from_left)}") == "-inf")
assert(format("{limit(reciprocal, 0, from_right)}") == "+inf")
assert(format("{limit(positive_pole, 0)}") == "+inf")
assert(format("{limit(positive_boundary, 0)}") == "+inf")
assert(format("{limit(negative_boundary, 0)}") == "-inf")
def Decimal computed_cosine()
    (cos(0.7))
end def
def Decimal relayed_cosine()
    (computed_cosine())
end def
def Decimal local_cosine()
    prec 8
    (computed_cosine())
end def
prec 100
val Decimal cosine_100 = 0.7648421872844884262558599901918649092682105503737033560729324582520658750437101630312019000526683327
assert(relayed_cosine() == cosine_100)
prec 200
val Decimal seed = 0.7
val Decimal cosine = 0.76484218728448842625585999019186490926821055037370335607293245825206587504371016303120190005266833274117721095897217354736453765475206891611893165525090317008240280866605450203793757586681896127993095
val Decimal cosine_local = 0.76484219
assert(cos(seed) == cosine and relayed_cosine() == cosine)
assert(local_cosine() == cosine_local)
assert(round(-seed) == -1 and std.math.hypot(seed * 0, seed) == seed)
val Decimal tie = -1.5
assert(abs(tie) == 1.5 and floor(tie) == -2 and ceil(tie) == -1)
assert(trunc(tie) == -1 and round(tie) == -2)
assert(min(seed, tie) == tie and max(seed, tie) == seed and clamp(tie, -1, 2) == -1)
println("math domains ready")
'@ | Set-Content -LiteralPath $mathFixture -Encoding utf8
    Assert-Program 'math-domains' $mathFixture @('math domains ready')
    $decimalFixture = Join-Path $directory 'decimal-precision-fixture.ax'
    @'
def Decimal thirds(Decimal amount)
    (amount / 3)
end def

var Decimal pending
val Decimal negative = -0.7
val Decimal one = 1
pending = one
var Decimal zeroes[2]
assert(negative < 0 and pending == 1 and zeroes[0] == 0)
try
    val _value = thirds(pending)
    assert(false)
except ValueError
    println("calculation needs prec")
end try
try
    val _value = cos(negative)
    assert(false)
except ValueError
    println("cos needs prec")
end try
try
    val _value = abs(negative)
    assert(false)
except ValueError
    println("abs needs prec")
end try
prec 20
println("{thirds(pending)}")
'@ | Set-Content -LiteralPath $decimalFixture -Encoding utf8
    $decimalExpected = @('calculation needs prec', 'cos needs prec', 'abs needs prec', '0.33333333333333333333')
    Assert-Program 'decimal-precision' $decimalFixture $decimalExpected
    $promptSource = Join-Path $directory 'copied-source-fixture.ax'
    @'
>>> ... var total = 0
>>> for i in range [1, 3]
... >>> total += ...
...         i
    end for
if false
    if true
        assert(false)
else
    assert(false)
end if
assert(false)
else
    assert(total == 6)
   end if
/* This block is skipped.
>>> ... ignored
*/
val raw = """
... shown
>>> shown
"""
assert(raw == "\n... shown\n>>> shown\n")
... ... println("{total}")
>>> ... >>>
'@ | Set-Content -LiteralPath $promptSource -Encoding utf8
    Assert-Program 'copied-source' $promptSource @('6')
    $arrayFixture = Join-Path $directory 'array-operations-fixture.ax'
    @'
use std.array.remove as take
var int items[] = [4, 1, 3]
insert(items, 1, 9)
assert(remove(items, 1) == 9)
std.array.swap(items, 0, 2)
val ordered = sort(items)
assert(items[0] == 3 and items[1] == 1 and items[2] == 4)
assert(ordered[0] == 1 and ordered[1] == 3 and ordered[2] == 4)
assert(take(items, 2) == 4 and len(items) == 2)
assert(remove("banana", "na") == "ba")
assert(text.remove("a-a", "-") == "aa")

var int fixed[3] = [3, 1, 2]
swap(fixed, 0, 2)
val int ordered_fixed[3] = array.sort(fixed)
assert(fixed[0] == 2 and fixed[2] == 3 and ordered_fixed[0] == 1)
var int[][] rows = [[3, 2], [1]]
array.insert(value = 8, items = rows[1], index = 1)
assert(remove(rows[0], index = 0) == 3)
assert(len(rows[0]) == 1 and rows[1][1] == 8)

try
    insert(items, 3, 7)
    assert(false)
except IndexError
    assert(len(items) == 2)
end try
try
    val _missing = array.remove(items, -1)
    assert(false)
except IndexError
    assert(items[0] == 3)
end try
println("array operations ready")
'@ | Set-Content -LiteralPath $arrayFixture -Encoding utf8
    $arrayOutput = 'array operations ready'
    Assert-Program 'array-operations' $arrayFixture @($arrayOutput)
    Assert-Diagnostic 'array-insert-fixed' ('var int items[2]', 'insert(items, 0, 1)' -join [char]10) 'requires a dynamic array'
    Assert-Diagnostic 'array-swap-immutable' ('val items = [1, 2]', 'swap(items, 0, 1)' -join [char]10) 'items is immutable'
    Assert-Diagnostic 'math-advanced-namespace' 'val _result = std.math.determinant([[1]])' 'unknown function std.math.determinant'
    Assert-Diagnostic 'math-basic-namespace' 'val _result = std.math.ntheory.gcd(4, 2)' 'unknown function std.math.ntheory.gcd'
    $guiBlocks = @'
window
    panel Content
        label
            text "Ready"
        end label
        label Status
            text "Waiting"
        end label
        button
            text "Confirm"
            on click
                create button Added in Content
                    text "Added"
                end create
                create label in Content
                    text "Anonymous"
                end create
            end on
        end button
    end panel
end window
'@
    $guiSyntaxFixture = Join-Path $directory 'gui-blocks.ax'
    Set-Content -LiteralPath $guiSyntaxFixture -Value $guiBlocks -Encoding utf8
    & $Compiler $guiSyntaxFixture --check
    if ($LASTEXITCODE) { throw 'GUI declaration or create block did not parse.' }
    Assert-Diagnostic 'gui-mismatched-create-end' ('create button Added in Content', '    text "Added"', 'end button' -join [char]10) 'expected end create'
    if ($Interpreter) {
        $arrayBytecode = Join-Path $directory 'array-operations.axb'
        & $Interpreter --emit-bytecode $arrayFixture -o $arrayBytecode
        if ($LASTEXITCODE -ne 0) { throw 'Array operations bytecode generation failed.' }
        $arrayBytecodeOutput = & $Interpreter --bytecode $arrayBytecode
        if ($LASTEXITCODE -ne 0 -or $arrayBytecodeOutput -cne $arrayOutput) { throw 'Array operations bytecode execution failed.' }
        $mathBytecode = Join-Path $directory 'math-domains.axb'
        & $Interpreter --emit-bytecode $mathFixture -o $mathBytecode
        if ($LASTEXITCODE) { throw 'Math bytecode generation failed.' }
        $mathOutput = & $Interpreter --bytecode $mathBytecode
        if ($LASTEXITCODE -or $mathOutput -cne 'math domains ready') { throw 'Math bytecode execution failed.' }
        $decimalBytecode = Join-Path $directory 'decimal-precision.axb'
        & $Interpreter --emit-bytecode $decimalFixture -o $decimalBytecode
        if ($LASTEXITCODE) { throw 'Decimal bytecode generation failed.' }
        $decimalOutput = & $Interpreter --bytecode $decimalBytecode
        if ($LASTEXITCODE -or ($decimalOutput -join [char]10) -cne ($decimalExpected -join [char]10)) {
            throw 'Decimal bytecode execution failed.'
        }
        $promptBytecode = Join-Path $directory 'copied-source.axb'
        & $Interpreter --emit-bytecode $promptSource -o $promptBytecode
        if ($LASTEXITCODE) { throw 'Copied source bytecode generation failed.' }
        $promptOutput = & $Interpreter --bytecode $promptBytecode
        if ($LASTEXITCODE -or $promptOutput -cne '6') { throw 'Copied source bytecode execution failed.' }
    }

    $outputSource = Join-Path $directory "output-source$suffix"
    $outputCode = 'println("custom output ready")'
    Set-Content -LiteralPath $outputSource -Value $outputCode -Encoding utf8
    $relativeOutput = "$relativeDirectory/custom output/tools/smoke.bin"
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
    println()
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
                $expected = "Hi 你好 🙂" + [char]10 + [char]10 + '{}' + [char]10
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
    Assert-Diagnostic 'system_missing_use' 'val _pid = winapi.kernel32.GetCurrentProcessId()' 'requires use'
    if ($IsWindows) {
        Assert-Diagnostic 'system_wrong_target' 'use lxapi.libc.gettid' 'unavailable for the windows target'
        Assert-Diagnostic 'system_shadowed_os' ('val os = "windows"', 'if os == "linux"', '    use lxapi.libc.gettid', 'end if' -join [char]10) 'unavailable for the windows target'
        Assert-Diagnostic 'system_raw_pointer' ('use winapi.kernel32.QueryPerformanceCounter', 'val _read = QueryPerformanceCounter(null)' -join [char]10) 'requires an unsafe block'
    }
    Assert-Diagnostic 'move' ('var a = "text"', 'val mv b = a', 'println("{a}")' -join [char]10) 'a was moved'
    Assert-Diagnostic 'partial_return_group' ('def int answer()', '    (2 + 3) ** 2', 'end def' -join [char]10) 'can finish without returning a value'
    Assert-Diagnostic 'bad_end' ('if true', '    println("hi")', '    end for' -join [char]10) 'expected end if'
    Assert-Diagnostic 'backward_goto' ('@earlier', 'println("hi")', 'goto earlier' -join [char]10) 'only jump downward'
    Assert-Diagnostic 'backward_goto_block' ('start earlier', 'end earlier', 'goto earlier' -join [char]10) 'only jump downward'
    Assert-Diagnostic 'backward_goto_from_macro' ('macro jump_back()', '    goto earlier', 'end macro', '@earlier', 'jump_back()' -join [char]10) 'only jump downward'
    Assert-Diagnostic 'same_line_goto' 'goto destination; @destination' 'only jump downward'
    Assert-Diagnostic 'duplicate_jump_target' ('@destination', 'if true', '    start destination', '    end destination', 'end if' -join [char]10) 'duplicate label destination'
    Assert-Diagnostic 'reserved_jump_target' 'goto int' 'goto target int is a reserved name'
    Assert-Diagnostic 'keyword_jump_target' 'goto while' 'cannot use a language keyword or literal'
    Assert-Diagnostic 'declared_jump_target' ('goto destination', 'val destination = 1', '@destination' -join [char]10) 'conflicts with a declaration'
    Assert-Diagnostic 'mismatched_jump_block' ('start destination', '    end elsewhere' -join [char]10) 'expected end destination'
    Assert-Diagnostic 'for_missing_separator' ('for int i = 1 || i++', 'end for' -join [char]10) 'expected ||'
    Assert-Diagnostic 'for_step_body_scope' ('for i = 1 || i < 3 || i += body_value', '    val body_value = 1', 'end for' -join [char]10) 'unknown variable body_value'
    Assert-Diagnostic 'for_duplicate_initializer_name' ('for (x, x) = (1, 2) || x < 3 || x++', 'end for' -join [char]10) 'duplicate name x'
    Assert-Diagnostic 'removed_collect' 'collect()' 'unknown function collect'
    Assert-Diagnostic 'len_arity' 'val _value = len()' 'len expects one argument'
    Assert-Diagnostic 'len_type' 'val _value = len(1)' 'len expects an array or a string'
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
    Assert-Diagnostic 'comprehension_filter_type' 'var _values = {n in [1, 2] if n | n}' 'expected bool'
    Assert-Diagnostic 'stored_multi' 'val data = ("hello", 5, true)' 'multiple values require'
    Assert-Diagnostic 'multi_arity' 'val (a, b) = (1, 2, 3)' 'expected 2 values, got 3'
    Assert-Diagnostic 'multi_immutable' ('val (a, b) = (1, 2)', '(a, b) = (2, 1)' -join [char]10) 'a is immutable'
    Assert-Diagnostic 'multi_result_arity' ('def (int, bool) broken()', '    ((1, true, 3))', 'end def' -join [char]10) 'expected 2 values, got 3'
    Assert-Diagnostic 'multi_result_scalar' 'val result = divmod(7, 2)' 'multiple return values must be received together'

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

    Assert-Diagnostic 'legacy_dot' 'val _x = std..math..sin(0)' 'use . for namespace and member access'
    Assert-Diagnostic 'duplicate_import' ('use std.math.sin', 'use std.math.sin' -join [char]10) 'duplicate name sin in this scope'
    Assert-Diagnostic 'import_conflict' ('use std.math.sin as sine', 'val sine = 1' -join [char]10) 'duplicate name sine in this scope'
    Assert-Diagnostic 'reserved_std' 'val std = 1' 'std is a reserved name'
    Assert-Diagnostic 'bad_cli_schema' ('args ProgramArgs', '    flag alpha', '        short "x"', '    end flag', '    flag beta', '        short "x"', '    end flag', 'end args' -join [char]10) 'duplicate short option -x'
    Assert-Diagnostic 'cli_needs_end_args' ('args ProgramArgs', 'end' -join [char]10) 'expected end args'
    Assert-Diagnostic 'cli_needs_schema' 'val _a = parse_args()' 'parse_args expects a named CLI configuration'
    $cliConfig = "args Options`n    flag verbose`n    end flag`nend args"
    Assert-Diagnostic 'cli_rejects_explicit_array' ($cliConfig, 'val str[] argv = ["-v"]', 'val _parsed = parse_args(Options, argv)' -join [char]10) 'parse_args accepts only a CLI configuration name'
    Assert-Diagnostic 'cli_rejects_named_tokens' "$cliConfig`nval _parsed = std.cli.parse_args(config = Options, tokens = [])" 'parse_args accepts only a CLI configuration name'
    Assert-Diagnostic 'thread_global_access' 'val u64 global = 1
def u64 worker()
    (global)
end def
val _worker = tspawn(worker)' 'a thread entry or its callees access file-scope variables'
    Assert-Diagnostic 'layout_unknown_field' 'struct Pair
    u32 size
end struct
val _bytes = offset_of(Pair, missing)' 'unknown field missing'

    Write-Output 'Native programs, compiler diagnostics, system API imports, and compiler CLI checks passed.'
    if ($Interpreter) {
        $standalone = Join-Path $directory 'standalone-axtra'
        New-Item -ItemType Directory -Force -Path $standalone | Out-Null
        $runner = Join-Path $standalone "axtra$suffix"
        Copy-Item -LiteralPath $Interpreter -Destination $runner -Force
        $source = Join-Path $standalone 'direct.ax'
        Set-Content -LiteralPath $source -Encoding utf8 -Value 'val i32 n = 7
println("{n + 1}")
exit(n)'
        $toolPath = $env:PATH
        Push-Location -LiteralPath $standalone
        try {
            $env:PATH = $standalone
            $direct = & $runner $source
            if ($LASTEXITCODE -ne 7 -or $direct -cne '8') {
                throw 'Standalone interpreter output or exit code differs.'
            }
        } finally {
            $env:PATH = $toolPath
            Pop-Location
        }
        if (@(Get-ChildItem -LiteralPath $standalone -Force -Name | Where-Object { $_ -ne "axtra$suffix" -and $_ -ne 'direct.ax' }).Count) {
            throw 'Interpreter left an output file alongside the source.'
        }
        $scriptNoArguments = & $Interpreter (Join-Path $directory 'cli.ax')
        if ($LASTEXITCODE -ne 0 -or $scriptNoArguments -cne 'no arguments') {
            throw 'Interpreted CLI parsing did not return null without process arguments.'
        }
        $scriptHelp = & $Interpreter (Join-Path $directory 'cli.ax') --help
        if ($LASTEXITCODE -ne 0 -or ($scriptHelp -join [char]10) -cne $joinedHelp) {
            throw 'Interpreter did not pass --help through to the program.'
        }
        $command = & $Interpreter -c 'println("{args()[0]}")' '--script-option'
        if ($LASTEXITCODE -ne 0 -or $command -cne '--script-option') {
            throw 'Interpreter -c did not execute source or forward arguments.'
        }
        $stdin = 'println("piped source")' | & $Interpreter -
        if ($LASTEXITCODE -ne 0 -or $stdin -cne 'piped source') { throw 'Interpreter - failed.' }
        $stdin = 'println("implicit source")' | & $Interpreter
        if ($LASTEXITCODE -ne 0 -or $stdin -cne 'implicit source') { throw 'Implicit stdin source failed.' }
        $help = & $Interpreter -h | Out-String
        if ($LASTEXITCODE -ne 0 -or $help -cnotmatch '^Usage: axtra ' -or $help -notmatch '-c code') {
            throw 'Interpreter help is missing the axtra command or its options.'
        }
        $version = & $Interpreter -V
        if ($LASTEXITCODE -ne 0 -or $version -cnotmatch '^axtra \d+\.\d+\.\d+') {
            throw "Interpreter version did not identify axtra. Actual: $version"
        }
        $promptSource = Join-Path $directory 'output-prompt.ax'
        Set-Content -LiteralPath $promptSource -Encoding utf8 -Value 'val answer = input("ready{{}}")
print("again")
val next = io.read_line("stdin")
println("{answer}:{next}")'
        $promptBinary = Join-Path $directory "output-prompt$suffix"
        & $Compiler $promptSource -o $promptBinary
        if ($LASTEXITCODE) { throw 'Output prompt compilation failed.' }
        foreach ($promptRunner in $promptBinary, $Interpreter) {
            $start = [Diagnostics.ProcessStartInfo]::new($promptRunner)
            if ($promptRunner -eq $Interpreter) { $start.ArgumentList.Add($promptSource) }
            $start.UseShellExecute = $false
            $start.RedirectStandardInput = $true
            $start.RedirectStandardOutput = $true
            $process = [Diagnostics.Process]::Start($start)
            try {
                foreach ($word in 'ready', 'again') {
                    $chars = [char[]]::new(5)
                    $task = $process.StandardOutput.ReadBlockAsync($chars, 0, $chars.Length)
                    if (-not $task.Wait(5000) -or ($chars -join '') -cne $word) {
                        throw "Missing prompt before input from $promptRunner."
                    }
                    $process.StandardInput.WriteLine('yes')
                }
                $process.StandardInput.Close()
                if (-not $process.WaitForExit(5000) -or $process.ExitCode -ne 0 -or
                    $process.StandardOutput.ReadLine() -cne 'yes:yes') {
                    throw "Output prompt input did not finish for $promptRunner."
                }
            } finally {
                if (-not $process.HasExited) { $process.Kill() }
                $process.Dispose()
            }
        }
        $repl = @(
            'help'
            'help()'
            'println("once")'
            'def int twice(int value)'
            '    (value * 2)'
            'end def'
            'n += 1'
            'var rejected = unknown_value'
            'assert(false)'
            'twice(n)'
            '771.56/120.56'
            '(3/4) as r64'
            '2u128'
            '1.1r128'
            '2i128'
            'def Decimal thirds()'
            '    val Decimal one = 1'
            '    (one / 3)'
            'end def'
            'thirds()'
            'prec 20'
            'def Decimal local_thirds()'
            '    prec 7'
            '    val Decimal one = 1'
            '    (one / 3)'
            'end def'
            'thirds()'
            'prec 40'
            'thirds()'
            'local_thirds()'
            'exit()'
            'println("after exit")'
        ) | & $Interpreter -i -c 'var n = 6' 2>&1 | Out-String
        if ($LASTEXITCODE -ne 0 -or ([regex]::Matches($repl, 'once')).Count -ne 1 -or
            $repl -notmatch '\.\.\. ' -or $repl -notmatch '>>> 14' -or $repl -notmatch '>>> 6\.399800928998' -or $repl -notmatch '(?m)^>>> 0\r?$' -or
            $repl -notmatch '(?m)^>>> 2\r?\n>>> 1\.1\r?\n>>> 2\r?$' -or
            $repl -notmatch '(?m)>>> 0\.3{20}\r?$' -or $repl -notmatch '(?m)>>> 0\.3{40}\r?$' -or
            $repl -notmatch '(?m)>>> 0\.3{7}\r?$' -or
            $repl -notmatch 'ValueError: Decimal calculation requires prec' -or
            $repl -notmatch 'unknown variable unknown_value' -or $repl -notmatch 'AssertionError' -or
            ([regex]::Matches($repl, 'Enter exit or exit\(\)')).Count -ne 2 -or $repl -match 'after exit') {
            throw "Interactive session did not retain state or recover from errors. Actual: $repl"
        }
        $pastedPrompt = @(
            'var total = 6'
            'for i in range [2,8]'
            '    total += i'
            '    ... end for'
            'total'
            'total += 1 + ...'
            '    2'
            'total'
            'exit'
            'println("after exit")'
        ) | & $Interpreter -i 2>&1 | Out-String
        if ($LASTEXITCODE -ne 0 -or
            ([regex]::Matches($pastedPrompt, 'only whitespace or a comment may follow \.\.\.')).Count -ne 1 -or
            $pastedPrompt -notmatch '(?m)>>> 6\r?$' -or $pastedPrompt -notmatch '(?m)>>> 9\r?$' -or
            $pastedPrompt -match 'after exit') {
            throw "Interactive prompt paste did not recover. Actual: $pastedPrompt"
        }
        $copiedBlock = @(
            '>>> ... >>> var count = 0'
            '>>> >>> for i in range [2,4]'
            '... >>> ...'
            '... >>> ...     count += ...'
            '... ...         i'
            '... ... >>> ... end for'
            '>>> ... count'
            '>>> ... >>>'
            'for i in range [0,2)'
            '... >>> ... ... ...     count += 1'
            '>>> ... end for'
            'count'
            'val raw = """'
            '... stored'
            '>>> stored'
            '"""'
            'assert(raw == "\n... stored\n>>> stored\n")'
            '>>> ... val copied = """'
            '... ...     ... stored'
            '... >>>     >>> stored'
            '... ... """'
            'assert(copied == "\n    ... stored\n    >>> stored\n")'
            '>>> >>> ... exit'
            'println("after exit")'
        ) | & $Interpreter -i 2>&1 | Out-String
        if ($LASTEXITCODE -ne 0 -or $copiedBlock -match 'error:|AssertionError|after exit' -or
            $copiedBlock -notmatch '(?m)>>> 9\r?$' -or $copiedBlock -notmatch '(?m)>>> 11\r?$') {
            throw "Copied interactive block did not run. Actual: $copiedBlock"
        }
        foreach ($quit in 'exit', 'exit(0)', 'exit(7)') {
            $status = if ($quit -ceq 'exit(7)') { 7 } else { 0 }
            $output = @($quit, 'println("after exit")') | & $Interpreter -i 2>&1 | Out-String
            if ($LASTEXITCODE -ne $status -or $output -match 'after exit|error:') {
                throw "Interactive $quit failed. Actual: $output"
            }
        }
        Write-Output 'Interpreted programs, matching diagnostics, system APIs, standalone execution, and interpreter CLI checks passed.'
        Write-Output 'Interactive state, multiline input, error recovery, -c, -i, -h, and piped source passed.'
    }
} finally {
    Pop-Location
}


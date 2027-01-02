// Выражения
1 + 2 * 3 => 7
-(2 + 3) => -5
"a" & "b" => "ab"
"a""b" => "a""b"
"#(lf)" => "#(lf)"
0xFF => 255
1e3 => 1000
1 / 0 => #infinity
null + 1 => null
null < 1 => null
null = null => true
null & "a" => null
not true => false
true and null => null
false and null => false
true or null => true
true or error "x" => true
null ?? 5 => 5
if 1 < 2 then "yes" else "no" => "yes"
if null then 1 else 2 => !logical
"a" < 1 => !cannot apply operator <
"a" + 1 => !cannot apply operator +
{1..5} => {1, 2, 3, 4, 5}
{1, 3..5, 9} => {1, 3, 4, 5, 9}
{"a".."e"} => {"a", "b", "c", "d", "e"}
{1, 2} & {3} => {1, 2, 3}
{1, 2, 3}{1} => 2
{1, 2}{5}? => null
{1, 2}{5} => !enough elements
[a = 1, b = a + 1] => [a = 1, b = 2]
[a = 1, b = 2][b] => 2
[a = 1][c]? => null
[a = 1][c] => !wasn't found
[a = 1, b = 2, c = 3][[a], [c]] => [a = 1, c = 3]
[a = 1] & [a = 2, b = 3] => [a = 2, b = 3]
[Order Date = 1][Order Date] => 1
[#"x y" = 1] => [#"x y" = 1]
let a = 1, b = a + 1 in b => 2
let b = a + 1, a = 1 in b => 2
let unused = error "never", x = 1 in x => 1
let a = b, b = a in a => !cyclic
let f = (x) => x * 2 in f(4) => 8
let f = (x, optional y) => x + (y ?? 10) in {f(1), f(1, 2)} => {11, 3}
let f = (x as number) as text => Text.From(x) in f(5) => "5"
let f = (x as number) => x in f("a") => !type text to type number
let f = (x) => x in f(1, 2) => !2 arguments were passed
let fact = (n) => if n <= 1 then 1 else n * @fact(n - 1) in fact(10) => 3628800
List.Transform({1, 2, 3}, each _ * 10) => {10, 20, 30}
(try error "boom")[HasError] => true
(try error "boom")[Error][Message] => "boom"
(try 1)[Value] => 1
try error "x" otherwise 7 => 7
try error "x" catch (e) => e[Message] & "!" => "x!"
try error "x" catch () => 3 => 3
error [Reason = "R", Message = "M"] => !M
(try error [Reason = "R", Message = "M", Detail = 5])[Error][Detail] => 5
1 is number => true
null is nullable text => true
null is text => false
"a" as text => "a"
"a" as number => !type text to type number
1 meta [IsParameterQuery = true] => 1
... => !not specified
Value.Is(1, type number) => true
Type.Is(type number, type any) => true
each _ + 1 => !no constant expression
NoSuch.Function(1) => !is not supported
nothing => !wasn't recognized
// Числа
Number.Round(2.5) => 2
Number.Round(3.5) => 4
Number.Round(1.005, 2) => 1
Number.Round(2.5, 0, RoundingMode.AwayFromZero) => 3
Number.Round(-2.5, 0, RoundingMode.Up) => -2
Number.Round(1234, -2) => 1200
Number.RoundUp(1.21, 1) => 1.3
Number.RoundDown(-1.5) => -2
Number.RoundTowardZero(-1.5) => -1
Number.Mod(7, 3) => 1
Number.Mod(-7, 3) => -1
Number.IntegerDivide(7, 2) => 3
Number.Power(2, 10) => 1024
Number.Sqrt(16) => 4
Number.Abs(-3) => 3
Number.Sign(-3) => -1
Number.Factorial(5) => 120
Number.Combinations(5, 2) => 10
Number.IsOdd(3) => true
Number.BitwiseAnd(12, 10) => 8
Number.From("1,234.5") => 1234.5
Number.From("1 234,5", "ru-RU") => 1234.5
Number.From("abc") => !couldn't parse
Number.From(null) => null
Number.From(#date(2027, 1, 2)) => 46389
Number.FromText("50%") => 0.5
Number.ToText(1234.5, "N2") => "1,234.50"
Number.ToText(0.256, "P1", "en-US") => "25.6%"
Number.ToText(5, "000") => "005"
Int64.From(2.5) => 2
Int64.From("12") => 12
Byte.From(300) => !out of range
Currency.From(1.23456) => 1.2346
// Текст
Text.Length("привет") => 6
Text.Upper("привет") => "ПРИВЕТ"
Text.Proper("hello wORLD") => "Hello World"
Text.Start("hello", 2) => "he"
Text.End("hello", 3) => "llo"
Text.Middle("hello", 1, 3) => "ell"
Text.Range("hello", 1, 9) => !outside the text
Text.At("abc", 1) => "b"
Text.Trim("  a b  ") => "a b"
Text.TrimStart("001", "0") => "1"
Text.Split("a,b,c", ",") => {"a", "b", "c"}
Text.SplitAny("a,b;c", ",;") => {"a", "b", "c"}
Text.Combine({"a", null, "b"}, "-") => "a-b"
Text.Replace("aXbX", "X", "") => "ab"
Text.Contains("Hello", "ell") => true
Text.Contains("Hello", "HELL", Comparer.OrdinalIgnoreCase) => true
Text.StartsWith("Hello", "He") => true
Text.PositionOf("banana", "a") => 1
Text.PositionOf("banana", "a", Occurrence.Last) => 5
Text.PositionOf("banana", "a", Occurrence.All) => {1, 3, 5}
Text.PositionOf("banana", "x") => -1
Text.BeforeDelimiter("a-b-c", "-") => "a"
Text.BeforeDelimiter("a-b-c", "-", 1) => "a-b"
Text.AfterDelimiter("a-b-c", "-", {0, RelativePosition.FromEnd}) => "c"
Text.BetweenDelimiters("x(1)y(2)", "(", ")") => "1"
Text.BetweenDelimiters("x(1)y(2)", "(", ")", 1) => "2"
Text.PadStart("7", 3, "0") => "007"
Text.Insert("abc", 1, "X") => "aXbc"
Text.RemoveRange("abcdef", 1, 2) => "adef"
Text.Remove("a1b2", {"0".."9"}) => "ab"
Text.Select("a1b2", {"0".."9"}) => "12"
Text.Reverse("abc") => "cba"
Text.Repeat("ab", 3) => "ababab"
Text.ToList("abc") => {"a", "b", "c"}
Text.Format("#{0} and #{1}", {"a", 2}) => "a and 2"
Text.Format("#[name]!", [name = "x"]) => "x!"
Text.From(1.5, "ru-RU") => "1,5"
Text.From(#date(2027, 1, 2), "ru-RU") => "02.01.2027"
Text.From(#datetime(2027, 1, 2, 15, 4, 5), "en-US") => "1/2/2027 3:04:05 PM"
Text.From(true) => "true"
Character.FromNumber(65) => "A"
Character.ToNumber("A") => 65
Text.FromBinary(Text.ToBinary("привет")) => "привет"
Binary.ToText(Text.ToBinary("abc"), BinaryEncoding.Base64) => "YWJj"
// Даты
Date.Year(#date(2027, 1, 2)) => 2027
#date(2027, 2, 30) => !out of range
Date.AddDays(#date(2027, 1, 31), 1) => #date(2027, 2, 1)
Date.AddMonths(#date(2027, 1, 31), 1) => #date(2027, 2, 28)
Date.AddYears(#date(2024, 2, 29), 1) => #date(2025, 2, 28)
Date.StartOfMonth(#date(2027, 1, 20)) => #date(2027, 1, 1)
Date.EndOfMonth(#date(2027, 2, 20)) => #date(2027, 2, 28)
Date.StartOfQuarter(#date(2027, 5, 20)) => #date(2027, 4, 1)
Date.StartOfWeek(#date(2027, 1, 2), Day.Monday) => #date(2026, 12, 28)
Date.EndOfWeek(#date(2027, 1, 2), Day.Monday) => #date(2027, 1, 3)
Date.DayOfWeek(#date(2027, 1, 2), Day.Monday) => 5
Date.DayOfWeekName(#date(2027, 1, 2), "ru-RU") => "суббота"
Date.MonthName(#date(2027, 1, 2), "en-US") => "January"
Date.DayOfYear(#date(2027, 2, 1)) => 32
Date.DaysInMonth(#date(2024, 2, 1)) => 29
Date.QuarterOfYear(#date(2027, 5, 1)) => 2
Date.WeekOfYear(#date(2027, 1, 4), Day.Monday) => 2
Date.IsLeapYear(#date(2024, 1, 1)) => true
Date.FromText("02.01.2027", "ru-RU") => #date(2027, 1, 2)
Date.FromText("02-Jan-27", [Format = "dd-MMM-yy", Culture = "en-US"]) => #date(2027, 1, 2)
Date.FromText("2027-13-01") => !couldn't parse
Date.ToText(#date(2027, 1, 2), "yyyy-MM-dd") => "2027-01-02"
Date.ToText(#date(2027, 1, 2), "d MMMM yyyy", "ru-RU") => "2 января 2027"
Date.ToText(#date(2027, 1, 2), [Format = "MMM yy", Culture = "en-US"]) => "Jan 27"
Date.From(46389) => #date(2027, 1, 2)
Date.ToRecord(#date(2027, 1, 2)) => [Year = 2027, Month = 1, Day = 2]
Duration.Days(#date(2027, 1, 10) - #date(2027, 1, 1)) => 9
Duration.TotalHours(#duration(1, 2, 30, 0)) => 26.5
Duration.ToText(#duration(1, 2, 3, 4)) => "1.02:03:04"
#date(2027, 1, 1) + #duration(2, 0, 0, 0) => #date(2027, 1, 3)
DateTime.Date(#datetime(2027, 1, 2, 3, 4, 5)) => #date(2027, 1, 2)
Time.Hour(#time(13, 5, 0)) => 13
Time.ToText(#time(13, 5, 0), "HH:mm") => "13:05"
DateTimeZone.ToText(DateTimeZone.SwitchZone(#datetimezone(2027, 1, 2, 12, 0, 0, 3, 0), 0), "yyyy-MM-dd HH:mm zzz") => "2027-01-02 09:00 +00:00"
List.Dates(#date(2027, 1, 30), 3, #duration(1, 0, 0, 0)) => {#date(2027, 1, 30), #date(2027, 1, 31), #date(2027, 2, 1)}
// Списки
List.Sum({1, null, 2}) => 3
List.Sum({}) => null
List.Sum({0.1, 0.2, 0.3}) => 0.6
List.Sum({1, "a"}) => !type text to type number
List.Average({1, 2, null}) => 1.5
List.Max({3, 9, 2}) => 9
List.Min({}, 5) => 5
List.Median({5, 1, 3}) => 3
List.Median({4, 1, 3, 2}) => 2.5
List.Mode({1, 2, 2, 3}) => 2
List.StandardDeviation({1, 2, 3, 4}) => 1.2909944487358056
List.Percentile({1, 2, 3, 4}, 0.25) => 1.75
List.Count({1, null}) => 2
List.NonNullCount({1, null}) => 1
List.Distinct({1, 2, 1}) => {1, 2}
List.Distinct({"a", "A"}, Comparer.OrdinalIgnoreCase) => {"a"}
List.Contains({1, 2}, 2) => true
List.ContainsAny({1, 2}, {5, 2}) => true
List.ContainsAll({1, 2}, {1, 5}) => false
List.Sort({3, 1, 2}) => {1, 2, 3}
List.Sort({3, 1, 2}, Order.Descending) => {3, 2, 1}
List.Sort({"bb", "a", "ccc"}, each Text.Length(_)) => {"a", "bb", "ccc"}
List.Sort({"bb", "a", "ccc"}, {each Text.Length(_), Order.Descending}) => {"ccc", "bb", "a"}
List.Sort({2, 3, 1}, (x, y) => Value.Compare(y, x)) => {3, 2, 1}
List.Sort({"b", true, 10, null, "a", 2, #date(2024, 1, 1)}) => {null, #date(2024, 1, 1), 2, 10, true, "a", "b"}
List.Sort({1, "a", 2}, Order.Descending) => {"a", 2, 1}
List.Sort({1, {2}}) => !cannot compare
List.MaxN({1, "a"}, 1) => !cannot compare
Value.Compare("a", 1) => 1
Value.Compare(#duration(0, 5, 0, 0), #time(12, 0, 0)) => 1
"a" > 1 => !cannot apply operator
List.Select({1, 2, 3, 4}, each Number.IsEven(_)) => {2, 4}
List.Accumulate({1, 2, 3}, 0, (s, x) => s + x) => 6
List.Generate(() => 1, each _ < 20, each _ * 2) => {1, 2, 4, 8, 16}
List.Generate(() => [i = 0], each [i] < 3, each [i = [i] + 1], each [i]) => {0, 1, 2}
List.Zip({{1, 2}, {"a"}}) => {{1, "a"}, {2, null}}
List.Difference({1, 2, 2, 3}, {2}) => {1, 2, 3}
List.Intersect({{1, 2, 3}, {2, 3, 4}}) => {2, 3}
List.Union({{1, 2}, {2, 3}}) => {1, 2, 3}
List.RemoveNulls({1, null, 2}) => {1, 2}
List.RemoveItems({1, 2, 3, 2}, {2}) => {1, 3}
List.FirstN({1, 2, 3, 1}, each _ < 3) => {1, 2}
List.LastN({1, 2, 3}, 2) => {2, 3}
List.Skip({1, 2, 3}, 1) => {2, 3}
List.Range({1, 2, 3, 4}, 1, 2) => {2, 3}
List.Reverse({1, 2}) => {2, 1}
List.PositionOf({"a", "b"}, "b") => 1
List.Split({1, 2, 3}, 2) => {{1, 2}, {3}}
List.Numbers(1, 3, 2) => {1, 3, 5}
List.ReplaceMatchingItems({1, 2, 3}, {{1, 9}}) => {9, 2, 3}
List.Single({5}) => 5
List.Single({}) => !expected one
List.TransformMany({1, 2}, each {_, _ * 10}, (x, y) => x + y) => {2, 11, 4, 22}
// Записи
Record.AddField([a = 1], "b", 2) => [a = 1, b = 2]
Record.RemoveFields([a = 1, b = 2], "a") => [b = 2]
Record.RemoveFields([a = 1], "x") => !wasn't found
Record.RenameFields([a = 1], {"a", "z"}) => [z = 1]
Record.SelectFields([a = 1, b = 2], {"b", "q"}, MissingField.UseNull) => [b = 2, q = null]
Record.FieldNames([a = 1, b = 2]) => {"a", "b"}
Record.FieldOrDefault([a = 1], "b", 0) => 0
Record.FromList({1, 2}, {"x", "y"}) => [x = 1, y = 2]
Record.TransformFields([a = "5"], {"a", Number.From}) => [a = 5]
Record.ToTable([a = 1]) => #table({"Name", "Value"}, {{"a", 1}})
Record.ReorderFields([a = 1, b = 2], {"b", "a"}) => [b = 2, a = 1]
// Таблицы
#table({"A", "B"}, {{1, 2}}) => #table({"A", "B"}, {{1, 2}})
#table({"A", "A"}, {}) => !duplicated
#table({"A"}, {{1, 2}}) => !columns were given
#table({"A"}, {{1}, {2}})[A] => {1, 2}
#table({"A"}, {{1}, {2}}){1}[A] => 2
#table({"A", "B"}, {{1, "x"}, {2, "y"}}){[A = 2]}[B] => "y"
Table.FromRecords({[a = 1, b = 2], [a = 3, b = 4]}) => #table({"a", "b"}, {{1, 2}, {3, 4}})
Table.FromColumns({{1, 2}, {3}}, {"x", "y"}) => #table({"x", "y"}, {{1, 3}, {2, null}})
Table.FromList({"a,1", "b,2"}, null, {"k", "v"}) => #table({"k", "v"}, {{"a", "1"}, {"b", "2"}})
Table.FromList({1, 2}, Splitter.SplitByNothing(), {"n"}) => #table({"n"}, {{1}, {2}})
Table.SelectRows(#table({"A"}, {{1}, {null}, {3}}), each [A] > 1) => #table({"A"}, {{3}})
Table.AddColumn(#table({"A"}, {{1}, {2}}), "B", each [A] * 2, type number) => #table({"A", "B"}, {{1, 2}, {2, 4}})
Table.RenameColumns(#table({"A", "B"}, {{1, 2}}), {{"A", "X"}}) => #table({"X", "B"}, {{1, 2}})
Table.RemoveColumns(#table({"A", "B"}, {{1, 2}}), {"A"}) => #table({"B"}, {{2}})
Table.ReorderColumns(#table({"A", "B", "C"}, {{1, 2, 3}}), {"C", "A"}) => #table({"C", "B", "A"}, {{3, 2, 1}})
Table.Sort(#table({"A", "B"}, {{2, 1}, {1, 2}, {2, 0}}), {{"A", Order.Ascending}, {"B", Order.Ascending}}) => #table({"A", "B"}, {{1, 2}, {2, 0}, {2, 1}})
Table.Sort(#table({"A"}, {{1}, {3}, {2}}), {"A", Order.Descending}) => #table({"A"}, {{3}, {2}, {1}})
Table.Distinct(#table({"A", "B"}, {{1, 2}, {1, 2}, {1, 3}})) => #table({"A", "B"}, {{1, 2}, {1, 3}})
Table.Distinct(#table({"A", "B"}, {{1, 2}, {1, 3}}), {"A"}) => #table({"A", "B"}, {{1, 2}})
Table.Group(#table({"K", "V"}, {{"a", 1}, {"b", 2}, {"a", 3}}), {"K"}, {{"S", each List.Sum([V]), type number}, {"N", each Table.RowCount(_), Int64.Type}}) => #table({"K", "S", "N"}, {{"a", 4, 2}, {"b", 2, 1}})
Table.Group(#table({"K"}, {{"a"}, {"b"}, {"a"}}), "K", {{"N", Table.RowCount}}, GroupKind.Local) => #table({"K", "N"}, {{"a", 1}, {"b", 1}, {"a", 1}})
Table.Combine({#table({"A"}, {{1}}), #table({"B"}, {{2}})}) => #table({"A", "B"}, {{1, null}, {null, 2}})
Table.Join(#table({"id", "x"}, {{1, "a"}, {2, "b"}}), "id", #table({"id2", "y"}, {{1, "q"}, {1, "w"}}), "id2") => #table({"id", "x", "id2", "y"}, {{1, "a", 1, "q"}, {1, "a", 1, "w"}})
Table.Join(#table({"id"}, {{1}, {2}}), "id", #table({"k", "y"}, {{2, "b"}, {3, "c"}}), "k", JoinKind.FullOuter) => #table({"id", "k", "y"}, {{1, null, null}, {2, 2, "b"}, {null, 3, "c"}})
Table.ExpandTableColumn(Table.NestedJoin(#table({"id"}, {{1}, {2}}), "id", #table({"k", "y"}, {{1, "a"}}), "k", "N", JoinKind.LeftOuter), "N", {"y"}, {"N.y"}) => #table({"id", "N.y"}, {{1, "a"}, {2, null}})
Table.RowCount(Table.NestedJoin(#table({"id"}, {{1}, {2}}), "id", #table({"k"}, {{1}}), "k", "N", JoinKind.LeftAnti)) => 1
Table.ExpandRecordColumn(#table({"r"}, {{[a = 1]}, {null}}), "r", {"a"}) => #table({"a"}, {{1}, {null}})
Table.ExpandListColumn(#table({"k", "l"}, {{1, {5, 6}}, {2, {}}}), "l") => #table({"k", "l"}, {{1, 5}, {1, 6}, {2, null}})
Table.Pivot(#table({"id", "k", "v"}, {{1, "a", 5}, {1, "b", 6}, {2, "a", 7}}), {"a", "b"}, "k", "v") => #table({"id", "a", "b"}, {{1, 5, 6}, {2, 7, null}})
Table.Pivot(#table({"id", "k", "v"}, {{1, "a", 5}, {1, "a", 6}}), {"a"}, "k", "v", List.Sum) => #table({"id", "a"}, {{1, 11}})
Table.UnpivotOtherColumns(#table({"id", "a", "b"}, {{1, 5, null}, {2, 7, 8}}), {"id"}, "k", "v") => #table({"id", "k", "v"}, {{1, "a", 5}, {2, "a", 7}, {2, "b", 8}})
Table.Transpose(#table({"A", "B"}, {{1, 2}, {3, 4}})) => #table({"Column1", "Column2"}, {{1, 3}, {2, 4}})
Table.PromoteHeaders(#table({"Column1", "Column2"}, {{"n", "n"}, {1, 2}})) => #table({"n", "n_1"}, {{1, 2}})
Table.DemoteHeaders(#table({"A"}, {{1}})) => #table({"Column1"}, {{"A"}, {1}})
Table.TransformColumnTypes(#table({"A", "B"}, {{"1", "2027-01-02"}}), {{"A", Int64.Type}, {"B", type date}}) => #table({"A", "B"}, {{1, #date(2027, 1, 2)}})
Table.RowCount(Table.SelectRowsWithErrors(Table.TransformColumnTypes(#table({"A"}, {{"1"}, {"x"}}), {{"A", type number}}))) => 1
Table.ReplaceErrorValues(Table.TransformColumnTypes(#table({"A"}, {{"1"}, {"x"}}), {{"A", type number}}), {{"A", 0}}) => #table({"A"}, {{1}, {0}})
Table.RemoveRowsWithErrors(Table.TransformColumnTypes(#table({"A"}, {{"1"}, {"x"}}), {{"A", type number}}), {"A"}) => #table({"A"}, {{1}})
Table.TransformColumns(#table({"A", "B"}, {{" x ", 1}}), {{"A", Text.Trim, type text}}) => #table({"A", "B"}, {{"x", 1}})
Table.TransformColumns(#table({"A", "B"}, {{1, 2}}), {}, each _ + 1) => #table({"A", "B"}, {{2, 3}})
Table.TransformColumnNames(#table({"a", "b"}, {}), Text.Upper) => #table({"A", "B"}, {})
Table.ReplaceValue(#table({"A"}, {{"ab"}, {"b"}}), "b", "c", Replacer.ReplaceText, {"A"}) => #table({"A"}, {{"ac"}, {"c"}})
Table.ReplaceValue(#table({"A", "B"}, {{null, 5}}), null, each [B], Replacer.ReplaceValue, {"A"}) => #table({"A", "B"}, {{5, 5}})
Table.FillDown(#table({"A"}, {{1}, {null}, {2}}), {"A"}) => #table({"A"}, {{1}, {1}, {2}})
Table.FillUp(#table({"A"}, {{null}, {2}}), {"A"}) => #table({"A"}, {{2}, {2}})
Table.SplitColumn(#table({"A"}, {{"a-b"}, {"c"}}), "A", Splitter.SplitTextByDelimiter("-", QuoteStyle.Csv), {"A.1", "A.2"}) => #table({"A.1", "A.2"}, {{"a", "b"}, {"c", null}})
Table.CombineColumns(#table({"A", "B", "C"}, {{"x", "y", 1}}), {"A", "B"}, Combiner.CombineTextByDelimiter(" ", QuoteStyle.None), "M") => #table({"M", "C"}, {{"x y", 1}})
Table.AddIndexColumn(#table({"A"}, {{"x"}, {"y"}}), "i", 1, 1, Int64.Type) => #table({"A", "i"}, {{"x", 1}, {"y", 2}})
Table.DuplicateColumn(#table({"A"}, {{1}}), "A", "B") => #table({"A", "B"}, {{1, 1}})
Table.FirstN(#table({"A"}, {{1}, {2}, {3}}), 2) => #table({"A"}, {{1}, {2}})
Table.Skip(#table({"A"}, {{1}, {2}, {3}}), each [A] < 3) => #table({"A"}, {{3}})
Table.LastN(#table({"A"}, {{1}, {2}}), 1) => #table({"A"}, {{2}})
Table.AlternateRows(#table({"A"}, {{1}, {2}, {3}, {4}}), 0, 1, 1) => #table({"A"}, {{2}, {4}})
Table.ReverseRows(#table({"A"}, {{1}, {2}})) => #table({"A"}, {{2}, {1}})
Table.Max(#table({"A", "B"}, {{1, "x"}, {5, "y"}}), "A")[B] => "y"
Table.Schema(#table(type table [A = Int64.Type, B = text], {}))[TypeName] => {"Int64.Type", "Text.Type"}
Table.ColumnNames(#table({"A", "B"}, {})) => {"A", "B"}
Table.ToRecords(#table({"A"}, {{1}})) => {[A = 1]}
Table.AddRankColumn(#table({"A"}, {{5}, {7}, {5}}), "R", {"A", Order.Descending}) => #table({"A", "R"}, {{7, 1}, {5, 2}, {5, 2}})
Table.IsEmpty(#table({"A"}, {})) => true
Table.SelectColumns(#table({"A"}, {{1}}), "Z") => !wasn't found
Table.Profile(#table({"A"}, {{1}, {3}, {null}})){0}[Average] => 2
Table.Contains(#table({"A", "B"}, {{1, 2}}), [A = 1]) => true
Table.InsertRows(#table({"A"}, {{1}}), 0, {[A = 9]}) => #table({"A"}, {{9}, {1}})
// Форматы
Json.Document("{""a"": [1, null, true], ""b"": ""я\u044F""}") => [a = {1, null, true}, b = "яя"]
Json.Document("{bad") => !invalid JSON
Text.FromBinary(Json.FromValue([a = {1, "x"}, d = #date(2027, 1, 2)])) => "{""a"":[1,""x""],""d"":""2027-01-02""}"
Csv.Document("a;b#(lf)""x;y"";2", [Delimiter = ";"]) => #table({"Column1", "Column2"}, {{"a", "b"}, {"x;y", "2"}})
Table.PromoteHeaders(Csv.Document(Text.ToBinary("n,v#(cr,lf)a,1#(cr,lf)"), [Delimiter = ",", Columns = 2, Encoding = 65001])) => #table({"n", "v"}, {{"a", "1"}})
Xml.Document("<r><a k=""1"">x</a></r>"){0}[Value]{0}[Value] => "x"
Lines.FromText("a#(lf)b") => {"a", "b"}
Uri.EscapeDataString("a b&") => "a%20b%26"
File.Contents("/etc/passwd") => !not allowed
Web.Contents("https://example.com") => !not allowed
Expression.Evaluate("x + 1", [x = 2]) => 3
Function.Invoke(Text.Upper, {"a"}) => "A"
List.Transform({"1", "x"}, each try Number.From(_) otherwise -1) => {1, -1}
// Нечёткое соединение и группы похожих значений
Table.ToRows(Table.ExpandTableColumn(Table.FuzzyNestedJoin(#table({"a"}, {{"Иванов Пётр"}, {"Сидров"}, {null}}), "a", #table({"b"}, {{"пётр  иванов"}, {"Сидоров"}}), "b", "N", JoinKind.LeftOuter), "N", {"b"})) => {{"Иванов Пётр", "пётр  иванов"}, {"Сидров", "Сидоров"}, {null, null}}
Table.RowCount(Table.FuzzyNestedJoin(#table({"a"}, {{"Сидров"}}), "a", #table({"b"}, {{"Сидоров"}}), "b", "N", JoinKind.Inner, [Threshold=0.9])) => 0
Table.FuzzyNestedJoin(#table({"a"}, {{"СПб"}}), "a", #table({"b"}, {{"Санкт-Петербург"}}), "b", "N", JoinKind.Inner, [TransformationTable=#table({"From", "To"}, {{"спб", "Санкт-Петербург"}}), SimilarityColumnName="s"]){0}[N]{0}[s] => 1
Table.FuzzyNestedJoin(#table({"a"}, {{1}}), "a", #table({"b"}, {{"1"}}), "b", "N") => !compares text only
Table.AddFuzzyClusterColumn(#table({"c"}, {{"Москва"}, {"Масква"}, {"Тверь"}, {"москва"}}), "c", "k")[k] => {"Москва", "Москва", "Тверь", "Москва"}

// Ключи и разбиение таблиц
Table.Keys(Table.AddKey(#table({"Id","Name"}, {{1,"A"}}), {"Id"}, true)) => {[Columns = {"Id"}, Primary = true]}
let t = #table({"A"}, {{1}}), u = Table.AddKey(t, {"A"}, true) in {Table.Keys(t), Table.Keys(u)} => {{}, {[Columns = {"A"}, Primary = true]}}
let t = Table.AddKey(#table({"A","B"}, {}), {"A"}, true) in Table.Keys(Table.ReplaceKeys(t, {[Columns={"B","A"}, Primary=false]})) => {[Columns = {"B", "A"}, Primary = false]}
let t = Table.AddKey(#table({"A"}, {}), {"A"}, true) in Table.Keys(Table.ReplaceKeys(t, {})) => {}
let t = Table.AddKey(#table({"A","B"}, {}), {"A"}, true) in Type.TableKeys(Value.Type(Table.AddKey(t, {"B"}, false))) => {[Columns = {"A"}, Primary = true], [Columns = {"B"}, Primary = false]}
Table.AddKey(#table({"A"}, {}), {"B"}, true) => !the column B
Table.AddKey(#table({"A"}, {}), {"A","A"}, true) => !duplicated
Table.AddKey(#table({"A"}, {}), "A", true) => !list
Table.AddKey(#table({"A"}, {}), {"A"}, null) => !logical
Table.AddKey(Table.AddKey(#table({"A","B"}, {}), {"A"}, true), {"B"}, true) => !only one primary
Table.ReplaceKeys(#table({"A","B"}, {}), {[Columns={"A"}, Primary=true], [Columns={"B"}, Primary=true]}) => !only one primary
Type.ReplaceTableKeys(type table [A=number], {[Columns={"A"}]}) => !Primary
let k = Type.AddTableKey(type table [A=number], {"A"}, true) in Table.Keys(Table.FromRecords({[A=1]}, k)) => {[Columns = {"A"}, Primary = true]}
Table.PartitionKey(#table({"A"}, {})) => null
Table.PartitionKey(Table.ReplacePartitionKey(#table({"A"}, {}), {"A"})) => {"A"}
let t = Table.ReplacePartitionKey(#table({"A"}, {}), {"A"}) in Table.PartitionKey(Table.ReplacePartitionKey(t, null)) => null
Table.ReplacePartitionKey(#table({"A"}, {}), {"B"}) => !the column B
Table.PartitionValues(Table.ReplacePartitionKey(#table({"A","B","C"}, {{1,"a",7}, {1,"b",8}, {1,"a",9}, {2,null,7}}), {"B","A"})) => #table({"B", "A"}, {{"a", 1}, {"b", 1}, {null, 2}})
let k = Type.ReplaceTablePartitionKey(type table [A=number], {"A"}), t = #table(k, {{1}, {2}}) in Table.PartitionValues(Table.SelectRows(t, each [A] > 1)) => #table({"A"}, {{2}})
let t = Table.FromPartitions("Year", {{2025, #table({"A"}, {{1}, {2}})}, {2026, #table({"A"}, {{3}})}}, Int64.Type) in Table.PartitionValues(t) => #table({"Year"}, {{2025}, {2026}})
let t = Table.FromPartitions("Year", {{2025, #table({"A"}, {})}}, Int64.Type) in Type.TableColumn(Value.Type(Table.PartitionValues(t)), "Year") = Int64.Type => true
let t = Table.FromPartitions("Year", {{2025, Table.FromPartitions("Month", {{1, #table({"A"}, {{1}})}})}}) in Table.PartitionValues(t) => #table({"Month", "Year"}, {{1, 2025}})
let k = Type.ReplaceTablePartitionKey(type table [A=number], {"A"}), t = Value.ReplaceType(#table({"B"}, {{1}}), k) in Type.TablePartitionKey(Value.Type(Table.AddKey(t, {"A"}, true))) => {"A"}

// Типы
Record.FieldNames(Type.RecordFields(type [A = text, optional B = number])) => {"A", "B"}
Type.RecordFields(type [A = text, optional B = number])[B][Optional] => true
Type.RecordFields(type [A = text])[A][Type] = type text => true
Type.IsOpenRecord(type [A = text, ...]) => true
Type.IsOpenRecord(type [A = text]) => false
Type.IsOpenRecord(Type.OpenRecord(type [A = text])) => true
Type.IsOpenRecord(Type.ClosedRecord(type [A = text, ...])) => false
Type.ForRecord([A = [Type = type text, Optional = false]], false) = type [A = text] => true
Type.FunctionParameters(type function (x as number, optional y as text) as any) = [x = type number, y = type text] => true
Type.FunctionRequiredParameters(type function (x as number, optional y as text) as any) => 1
Type.FunctionReturn(type function (x as number) as text) = type text => true
Type.ForFunction([ReturnType = type number, Parameters = [X = type number]], 1) = type function (X as number) as number => true
Type.FunctionReturn(Value.Type((x as number) as text => "a")) = type text => true
Record.FieldNames(Type.FunctionParameters(Value.Type((x, y as number) => x))) => {"x", "y"}
Type.FunctionRequiredParameters(Value.Type((x, optional y) => x)) => 1
Type.TableRow(type table [A = text, B = number]) = type [A = text, B = number] => true
Type.TableKeys(Type.AddTableKey(type table [A = text, B = number], {"A"}, true)) => {[Columns = {"A"}, Primary = true]}
Type.TableKeys(Type.ReplaceTableKeys(type table [A = text], {[Columns = {"A"}, Primary = false]})) => {[Columns = {"A"}, Primary = false]}
Type.AddTableKey(type table [A = text], {"Z"}, true) => !the column Z
Type.TablePartitionKey(Type.ReplaceTablePartitionKey(type table [A = text], {"A"})) => {"A"}
Type.Facets(Type.ReplaceFacets(type text, [MaxLength = 20]))[MaxLength] => 20
Type.Facets(type text)[NumericScale] => null
Type.FunctionReturn(type text) => !expected a function type
JoinKind.Type = type number => true
Value.Is(Day.Monday, Day.Type) => true

// Двоичные данные
Binary.ToList(#binary({1, 2, 255})) => {1, 2, 255}
Binary.ToText(#binary("AQID"), BinaryEncoding.Hex) => "010203"
Binary.FromList({256}) => !from 0 to 255
Binary.ToList(Binary.Range(#binary({0, 1, 2, 3, 4}), 2)) => {2, 3, 4}
Binary.ToList(Binary.Range(#binary({0, 1, 2, 3, 4}), 1, 2)) => {1, 2}
List.Transform(Binary.Split(#binary({1, 2, 3}), 2), Binary.ToList) => {{1, 2}, {3}}
Text.FromBinary(Binary.Decompress(Binary.Compress(Text.ToBinary("привет"), Compression.GZip), Compression.GZip)) => "привет"
Text.FromBinary(Binary.Decompress(Binary.Compress(Text.ToBinary("привет"), Compression.Deflate), Compression.Deflate)) => "привет"
Text.FromBinary(Binary.Decompress(#binary("80jNyclXCM8vyklRBAA="), Compression.Deflate)) => "Hello World!"
Binary.Decompress(#binary({1, 2, 3}), Compression.GZip) => !damaged

// Двоичные форматы
BinaryFormat.Byte(#binary({7})) => 7
BinaryFormat.UnsignedInteger16(#binary({1, 2})) => 258
BinaryFormat.ByteOrder(BinaryFormat.UnsignedInteger16, ByteOrder.LittleEndian)(#binary({1, 2})) => 513
BinaryFormat.SignedInteger16(#binary({255, 254})) => -2
BinaryFormat.SignedInteger32(#binary({255, 255, 255, 254})) => -2
BinaryFormat.Double(#binary({63, 248, 0, 0, 0, 0, 0, 0})) => 1.5
BinaryFormat.Single(#binary({63, 192, 0, 0})) => 1.5
BinaryFormat.ByteOrder(BinaryFormat.Decimal, ByteOrder.LittleEndian)(#binary({57, 48, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 128})) => -123.45
BinaryFormat.7BitEncodedUnsignedInteger(#binary({172, 2})) => 300
BinaryFormat.Text(2)(#binary({65, 66, 67})) => "AB"
BinaryFormat.Text(BinaryFormat.Byte)(#binary({2, 65, 66, 67})) => "AB"
BinaryFormat.List(BinaryFormat.Byte)(#binary({1, 2, 3})) => {1, 2, 3}
BinaryFormat.List(BinaryFormat.Byte, 2)(#binary({1, 2, 3})) => {1, 2}
BinaryFormat.List(BinaryFormat.Byte, BinaryFormat.Byte)(#binary({2, 8, 9, 7})) => {8, 9}
BinaryFormat.List(BinaryFormat.Byte, (x) => x < 2)(#binary({1, 2, 3})) => {1, 2}
BinaryFormat.Record([A = BinaryFormat.UnsignedInteger16, B = BinaryFormat.Byte, C = "x"])(#binary({0, 1, 5})) => [A = 1, B = 5, C = "x"]
BinaryFormat.Length(BinaryFormat.List(BinaryFormat.Byte), 2)(#binary({1, 2, 3})) => {1, 2}
BinaryFormat.List(BinaryFormat.Length(BinaryFormat.Text(1), BinaryFormat.Byte))(#binary({2, 65, 66, 1, 67})) => {"A", "C"}
BinaryFormat.Transform(BinaryFormat.Byte, (x) => x + 1)(#binary({1})) => 2
BinaryFormat.Choice(BinaryFormat.Byte, (n) => BinaryFormat.Text(n))(#binary({2, 65, 66, 67})) => "AB"
BinaryFormat.Choice(BinaryFormat.Byte, (n) => BinaryFormat.Byte, type any, (a, b) => {a, b})(#binary({2, 9})) => {2, 9}
BinaryFormat.Group(BinaryFormat.Byte, {{1, BinaryFormat.Byte}, {2, BinaryFormat.Byte, BinaryOccurrence.Repeating}, {3, BinaryFormat.Byte, BinaryOccurrence.Optional, 0}})(#binary({2, 20, 1, 10, 2, 21})) => {10, {20, 21}, 0}
BinaryFormat.UnsignedInteger32(#binary({1, 2})) => !ended before
Binary.Length(BinaryFormat.Binary()(#binary({1, 2, 3}))) => 3

// Адреса, строки и культура
Uri.Parts("https://User:p%40ss@Site.ru:8080/a/b?x=1&y=%D0%90&x=2#top") => [Scheme = "https", Host = "site.ru", Port = 8080, Path = "/a/b", Query = [x = {"1", "2"}, y = "А"], Fragment = "top", UserName = "User", Password = "p@ss"]
Uri.Parts("http://site.ru")[[Port], [Path], [Query]] => [Port = 80, Path = "/", Query = []]
Uri.Parts("site.ru") => !absolute address
Combiner.CombineTextByPositions({0, 5, 10})({"abc", "def", "ghi"}) => "abc  def  ghi"
Combiner.CombineTextByRanges({{0, 1}, {3, 2}, {6, null}})({"abc", "def", "ghi"}) => "a  de ghi"
Culture.Current => "en-US"
WebMethod.Post => "POST"

// Строки таблиц
Table.PositionOfAny(#table({"A"}, {{1}, {2}, {3}}), {[A = 3], [A = 2]}) => 1
Table.PositionOfAny(#table({"A"}, {{1}, {2}, {3}}), {[A = 3], [A = 2]}, Occurrence.All) => {1, 2}
Table.ApproximateRowCount(#table({"A"}, {{1}, {2}})) => 2
Table.FromPartitions("Year", {{2025, #table({"A"}, {{1}, {2}})}, {2026, #table({"A"}, {{3}})}}) => #table({"A", "Year"}, {{1, 2025}, {2, 2025}, {3, 2026}})
Table.FuzzyJoin(#table({"A"}, {{"Москва"}, {"Тверь"}}), "A", #table({"B", "N"}, {{"Масква", 1}}), "B") => #table({"A", "B", "N"}, {{"Москва", "Масква", 1}})
Table.FuzzyJoin(#table({"A"}, {{"Москва"}, {"Тверь"}}), "A", #table({"B"}, {{"Масква"}}), "B", JoinKind.LeftOuter) => #table({"A", "B"}, {{"Москва", "Масква"}, {"Тверь", null}})
Table.FuzzyGroup(#table({"A", "N"}, {{"Москва", 1}, {"Тверь", 2}, {"москва", 4}, {"Масква", 8}}), "A", {{"S", each List.Sum([N]), type number}}) => #table({"A", "S"}, {{"Москва", 13}, {"Тверь", 2}})

// Таблицы XML
Xml.Tables("<shop><p id='1'><t>A</t></p><p id='2'><t>B</t><n>5</n></p></shop>"){0}[Table] => #table({"t", "n", "Attribute:id"}, {{"A", null, "1"}, {"B", "5", "2"}})
Xml.Tables("<shop><p id='1'><t>A</t></p><p id='2'/></shop>")[Name] => {"p"}
Xml.Tables("<r v='2'><c><i>1</i><i>2</i></c></r>"){0}[c] => #table({"i"}, {{#table({"Element:Text"}, {{"1"}, {"2"}})}})
Xml.Tables("<r v='2'><c>x</c></r>") => #table({"c", "Attribute:v"}, {{"x", "2"}})
Xml.Tables("<r") => !invalid XML
{1..3} => {1, 2, 3}
let x = 1, y = 3 in {x..y} => {1, 2, 3}

// Часы проверок стоят на полуночи 1 января 1 года
DateTime.IsInCurrentHour(#datetime(1, 1, 1, 0, 59, 59)) => true
DateTime.IsInCurrentHour(#datetime(1, 1, 1, 1, 0, 0)) => false
DateTime.IsInNextHour(#datetime(1, 1, 1, 1, 0, 0)) => true
DateTime.IsInNextNMinutes(#datetime(1, 1, 1, 0, 5, 59), 5) => true
DateTime.IsInNextNMinutes(#datetime(1, 1, 1, 0, 0, 30), 5) => false
DateTime.IsInCurrentSecond(#datetimezone(1, 1, 1, 3, 0, 0, 3, 0)) => true
DateTime.IsInPreviousNSeconds(null, 2) => null
DateTimeZone.FromFileTime(0) = #datetimezone(1601, 1, 1, 0, 0, 0, 0, 0) => true

# Power Query and the data model

Use these operations when a formula or `transform_range` is not enough: joining tables, unpivoting, several sources, measures with totals.

## Queries

`{"op":"set_query","name":"Totals","text":"let Source = Excel.CurrentWorkbook(){[Name=\"Sales\"]}[Content], Groups = Table.Group(Source, {\"City\"}, {{\"Total\", each List.Sum([Amount]), type number}}) in Groups"}` stores M text. Nothing is read yet. `"over":"Sales"` instead of `text` creates a query that reads a workbook table or name.

`{"op":"load_query","at":"Totals","sheet":"Totals"}` evaluates the query and writes a table to a new sheet. Without `sheet` a repeated call refreshes the existing table in place. `refresh_queries` refreshes every loaded query in order.

- A query sees workbook tables and names. To read a file, list it in `files`; the path must be in an allowed folder and match the text in the query. Tables of a PDF are listed by `Pdf.Tables(File.Contents(path))`: pick a row by `Id`, such as `{[Id="Table001"]}[Data]`. A saved web page is read with `Web.Page` or `Html.Table`. The network and databases are not available: `Web.Contents`, `OData.Feed` and `PostgreSQL.Database` work only in the RustOffice window, where the user gives consent.
- The change text shows the first rows and the number of cells with errors. Error cells are left blank on the sheet, so check that number before trusting the result.
- Cells below or beside the table are never overwritten. The operation fails and names the cell.

## Data model

A workbook with an Excel Power Pivot model: `{"op":"use_power_pivot"}` brings its tables, relationships, measures and KPIs into the model. Skip steps 1–4 then. The Excel model stays unchanged, new measures live only in RustOffice.

1. `set_model_table` adds a table from `sheet`, `query` or a DAX `formula`.
2. `set_relation` goes from the column with repeats to the column with unique keys: `{"op":"set_relation","from":"Sales[Product]","to":"Products[Id]"}`.
3. `set_measure` adds a DAX measure: `{"op":"set_measure","at":"Sales","name":"Total","formula":"SUM(Sales[Amount])"}`.
4. `set_kpi` gives a measure a goal and two thresholds in percent of it: `{"op":"set_kpi","at":"Total","goal":"100000","low":80,"high":100}`. It adds the measures `[Total Goal]` and `[Total Status]` with -1, 0 or 1.
5. `model_report` builds a pivot report with totals, `load_dax` loads any DAX table expression.
6. `set_model_column` with `sort_by` orders the values of a column by another one, for example month names by number: `{"op":"set_model_column","at":"Calendar","name":"Month","sort_by":"Month number"}`. It affects reports, pivot tables and CUBE functions, run `refresh_model` after it.
7. `create_pivot` with `"at":"ThisWorkbookDataModel"` makes a live pivot table on the model: `{"op":"create_pivot","at":"ThisWorkbookDataModel","rows":["Products[Group]"],"values":[{"field":"[Total]"}]}`. `set_pivot` changes fields, hidden items and order. `refresh_pivots` and `refresh_model` read the data again. If a model query reads files, run `refresh_model` with `files` first in the same batch. Slicers do not work with it. Excel sees plain cells.

`{"op":"model_report","name":"Report","plan":{"rows":["Products[Group]"],"columns":["Calendar[Year]"],"values":[{"name":"Total"}]}}`

A report does not follow the data by itself. `{"op":"refresh_model"}` recalculates every report where it stands, along with the CUBE formulas; list the files its queries read in `files`. A report is marked by a workbook name, so it survives inserted rows and a renamed sheet. If the report grows into a filled cell, the operation fails and names the cell. For time intelligence add a calendar with `"formula":"CALENDARAUTO()"`, set `date_column` and relate the date column to it.

CUBE functions read single numbers from the model, so a sheet can have any layout: `=CUBEVALUE("ThisWorkbookDataModel","[Measures].[Total]","[Products].[Group].&[Tea]")`. Each column is a hierarchy: `[Table].[Column].&[Value]`, the whole column is `[Table].[Column].[All]`, its values are `[Table].[Column].Children`. `CUBESET` also accepts `TopCount`, `Order`, `Filter`, `NonEmpty`, `CrossJoin`, `Union`, `Except` and similar set functions. Enter the formulas, then run `refresh_model` in the same batch: before that they keep the saved value. The change text reports how many CUBE formulas ended in an error. `CUBEKPIMEMBER` returns the value (1), goal (2) or status (3) of a KPI.

Excel opens the queries in its own editor. The RustOffice model is stored in the workbook, but Excel Power Pivot does not read it. An existing Excel model stays in the file unchanged.

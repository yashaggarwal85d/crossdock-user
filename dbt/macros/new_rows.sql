{#
  The rows that a model still has to work on, by a time column:
  - the days that the load plan has just loaded, if it gives start_date and end_date;
  - otherwise all rows from the newest day on that the model has;
  - all of them the first time, and with "Build the tables from nothing".
#}
{% macro new_rows(column) -%}
    {%- if not is_incremental() -%} 1 = 1
    {%- elif var('start_date') and var('end_date') -%}
        {{ column }} >= cast('{{ var("start_date") }}' as timestamp) and {{ column }} < cast('{{ var("end_date") }}' as timestamp)
    {%- else -%} {{ column }} >= (select coalesce(max({{ column }}), timestamp '1970-01-01 00:00:00') from {{ this }})
    {%- endif -%}
{%- endmacro %}

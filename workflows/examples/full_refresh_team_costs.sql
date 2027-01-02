-- For Oracle: what each head of a team costs together with everyone below, whatever the depth, and
-- which departments these people are in. CONNECT BY walks down the tree of employees.
--
-- shop.employees (id, name, manager_id, department_id, salary), shop.departments (id, name)
--
-- target: sales.team_costs
-- key: head_id
SELECT
    t.head_id,
    t.head,
    COUNT(*) AS people,
    MAX(t.depth) AS levels,
    SUM(t.salary) AS salaries,
    LISTAGG(DISTINCT d.name, ', ') WITHIN GROUP (ORDER BY d.name) AS departments
FROM (
    SELECT CONNECT_BY_ROOT e.id AS head_id, CONNECT_BY_ROOT e.name AS head, LEVEL AS depth, e.salary, e.department_id
    FROM shop.employees e
    CONNECT BY PRIOR e.id = e.manager_id
) t
LEFT JOIN shop.departments d ON d.id = t.department_id
GROUP BY t.head_id, t.head

-- Small authoring experiment. It returns a candidate plus a source map envelope;
-- the host must remove the envelope and canonicalize/compile the candidate.
local function object(values) return loom.object(values or {}) end
local function array(values) return loom.array(values or {}) end
local function fail(message) loom.fail(message) end
local function line_text(value) return loom.text(value or 0) end

local function build(input)
    if loom.kind(input) ~= "object" then fail("LOOM.BUILDER.INPUT: input must be an object") end
    local workflow
    if input.base == nil then
        workflow = object({})
    elseif loom.kind(input.base) == "null" then
        fail("LOOM.BUILDER.BASE_NULL: base cannot be explicit null")
    else
        workflow = input.base
    end
    if workflow.nodes == nil then workflow.nodes = object({}) end
    if loom.kind(workflow.nodes) == "null" or loom.kind(workflow.nodes) ~= "object" then
        fail("LOOM.BUILDER.NODES_TYPE: nodes must be an object")
    end

    local source_map = object({})
    local ids = {}
    local state_ids = {}
    local function list(value, field)
        if value == nil then return array({}) end
        if loom.kind(value) ~= "array" then
            fail("LOOM.BUILDER.LIST_TYPE: " .. field .. " must be an array")
        end
        return value
    end
    local function claim(id, line)
        if loom.kind(id) ~= "string" or id == "" then
            fail("LOOM.BUILDER.ID_INVALID at line " .. line_text(line))
        end
        if ids[id] or workflow.nodes[id] ~= nil then
            fail("LOOM.BUILDER.ID_CONFLICT: " .. id .. " at line " .. line_text(line))
        end
        ids[id] = true
    end
    local function id_for(prefix, spec)
        local id = spec.id or (prefix .. "." .. loom.slug(spec.key or ""))
        claim(id, spec.line or 0)
        source_map[id] = object({ file = input.sourceFile or "authoring.lua", line = spec.line or 0 })
        return id
    end
    local function require_line(spec)
        if loom.kind(spec.line) ~= "number" or spec.line < 1 or spec.line % 1 ~= 0 then
            fail("LOOM.BUILDER.SOURCE_LINE: each generated node needs a positive integer line")
        end
    end

    for _, spec in loom.ipairs(list(input.states, "states")) do
        require_line(spec)
        local id = id_for("state", spec)
        local outgoing = array({})
        for _, transition_id in loom.ipairs(list(spec.transitionIds, "transitionIds")) do outgoing[#outgoing + 1] = transition_id end
        state_ids[spec.key or id] = id
        workflow.nodes[id] = object({
            ["$kind"] = "state", id = id, name = spec.name,
            description = spec.description,
            groups = #outgoing == 0 and array({}) or array({ object({
                id = "group." .. loom.slug(id), strategy = "firstPass", cancelLosers = true,
                transitionIds = outgoing,
            }) }),
            waitBehavior = "blockUntilComplete",
        })
    end

    for _, spec in loom.ipairs(list(input.tasks, "tasks")) do
        require_line(spec)
        local id = id_for("transition", spec)
        if loom.kind(spec.target) ~= "string" or spec.target == "" then
            fail("LOOM.BUILDER.TARGET_MISSING: " .. id .. " at line " .. line_text(spec.line))
        end
        if loom.kind(spec.commandName) ~= "string" or spec.commandName == "" then
            fail("LOOM.BUILDER.COMMAND_NAME: " .. id .. " at line " .. line_text(spec.line))
        end
        if spec.parameters ~= nil and loom.kind(spec.parameters) ~= "object" and loom.kind(spec.parameters) ~= "null" then
            fail("LOOM.BUILDER.PARAMETERS_TYPE: " .. id .. " at line " .. line_text(spec.line))
        end
        local parameters = spec.parameters
        if parameters == nil then parameters = object({}) end
        local step_kind = spec.wait and "waitResume" or "subagentCall"
        workflow.nodes[id] = object({
            ["$kind"] = "command", id = id, name = spec.name, description = spec.description,
            targetNodeId = spec.target, stepKind = step_kind,
            guardExpression = object({ kind = "predicate", source = spec.guard or "return (true) == true", resultType = "bool" }),
            passExpression = object({ kind = "predicate", source = spec.pass or "return (true) == true", resultType = "bool" }),
            command = object({ kind = "tool", name = spec.commandName, parameters = parameters }),
        })
    end

    for _, spec in loom.ipairs(list(input.conditions, "conditions")) do
        require_line(spec)
        local branches = list(spec.branches, "branches")
        local branch_count = #branches
        if branch_count ~= 2 then
            fail("LOOM.BUILDER.CONDITION_ARITY: condition needs exactly two branches at line " .. line_text(spec.line))
        end
        local required = list(spec.requiredOutputs, "requiredOutputs")
        for branch_index, branch in loom.ipairs(branches) do
            require_line(branch)
            local id = id_for("transition", branch)
            if loom.kind(branch.target) ~= "string" or branch.target == "" then
                fail("LOOM.BUILDER.TARGET_MISSING: " .. id .. " at line " .. line_text(branch.line))
            end
            if (branch.guard ~= nil and loom.kind(branch.guard) ~= "string")
                or (branch.pass ~= nil and loom.kind(branch.pass) ~= "string") then
                fail("LOOM.BUILDER.EXPRESSION_TYPE: " .. id .. " at line " .. line_text(branch.line))
            end
            local produced = {}
            for _, path in loom.ipairs(list(branch.produces, "produces")) do produced[path] = true end
            for _, path in loom.ipairs(required) do
                if not produced[path] then
                    fail("LOOM.BUILDER.BRANCH_PRODUCER_MISSING: " .. path .. " in branch " .. line_text(branch_index) .. " at line " .. line_text(branch.line))
                end
            end
            workflow.nodes[id] = object({
                ["$kind"] = "expr", id = id, name = branch.name, description = branch.description,
                targetNodeId = branch.target, stepKind = "conditionBranch",
                guardExpression = object({ kind = "predicate", source = branch.guard or "return (true) == true", resultType = "bool" }),
                passExpression = object({ kind = "predicate", source = branch.pass or "return (true) == true", resultType = "bool" }),
            })
        end
    end

    for id, node in loom.pairs(workflow.nodes) do
        if node["$kind"] == "state" then
            for _, group in loom.ipairs(node.groups) do
              for _, transition_id in loom.ipairs(group.transitionIds) do
                if workflow.nodes[transition_id] == nil then
                    fail("LOOM.BUILDER.TRANSITION_UNKNOWN: " .. id .. " -> " .. loom.text(transition_id))
                end
            end
        end
        end
        if node.targetNodeId ~= nil and workflow.nodes[node.targetNodeId] == nil then
            fail("LOOM.BUILDER.TARGET_UNKNOWN: " .. id .. " -> " .. loom.text(node.targetNodeId))
        end
        if node["$kind"] ~= "state" and node["$kind"] ~= "command" and node["$kind"] ~= "expr" then
            fail("LOOM.BUILDER.NODE_TYPE: " .. id)
        end
    end
    local merged = {}
    for _, projection in loom.ipairs(list(input.parallelProjections, "parallelProjections")) do
        if loom.kind(projection) ~= "object" then fail("LOOM.BUILDER.PROJECTION_TYPE") end
        for path, value in loom.pairs(projection) do
            if merged[path] ~= nil then
                fail("LOOM.BUILDER.MERGE_CONFLICT: " .. path)
            end
            merged[path] = value
        end
    end
    return object({ workflow = workflow, sourceMap = source_map, startNodeId = state_ids[input.startKey or "start"], endNodeId = state_ids[input.endKey or "done"] })
end

local function Build(input)
    local candidate = build(input)
    local workflow = candidate.workflow
    workflow.instanceId = input.instanceId
    workflow.runtimeBinding = input.runtimeBinding
    workflow.runtimeVersion = input.runtimeVersion
    workflow.expressionBinding = object({ language = "lua", languageVersion = "5.4", contractId = "loom.expression.lua", contractVersion = "1" })
    workflow.context = workflow.context or object({})
    workflow.startNodeId = candidate.startNodeId
    workflow.currentNodeId = workflow.startNodeId
    workflow.endNodeId = candidate.endNodeId
    if workflow.startNodeId == nil or workflow.endNodeId == nil then
        fail("LOOM.BUILDER.ENTRY_TERMINAL_MISSING: startKey and endKey must name generated states")
    end
    workflow.status = input.ready == true and "readyToStart" or "drafting"
    workflow.history = array({})
    workflow.activeWaitGroups = array({})
    return workflow
end

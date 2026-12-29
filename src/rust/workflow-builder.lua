-- Supply a fresh unstarted graph in input.graph.
local function Build(input)
    local workflow = input.graph
    workflow.runtimeBinding = input.runtimeBinding
    workflow.runtimeVersion = input.runtimeVersion
    if input.instance then
        workflow.instanceId = input.instance
        workflow.runId = input.instance
    end
    return workflow
end

local function Edit(workflow, input)
    if input.description then
        workflow.description = input.description
    end
    return workflow
end

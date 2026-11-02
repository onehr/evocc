import EvoIR.Core.ValidatorStatementTransfer
import EvoIR.Core.SwitchSource

/-! The `switch` statement in the validator machine. The selector is an expression. The
dispatch enters the checked statements from a label to the end of the body as a compound
statement. The frame `switchEnd` turns a `break` into normal completion and passes every other
exit on. -/
namespace EvoIR.Core.Source

theorem validator_switch_control_preserves (program : Program) (entryType : IntType)
    (checked : CheckedSourceProgram program) (state : State) (callees : List Function)
    (selector : Expr) (labels : List SwitchLabel) (items : List BlockItem)
    (context : ValidatorFunctionContext program state.functionId callees)
    (task : ValidatorStatementTask callees (.switch selector labels items))
    (result : task.result = context.function.returnType)
    (models : task.environment.Models state.locals)
    (tail : ValidatorContinuation program entryType state.functionId task.output state.continuation) :
    ValidatorMachineInvariant program entryType
      (enterStatement state (.switch selector labels items)) := by
  obtain ⟨fuel, facts, fuelEq, accepted, _, _⟩ :=
    checked_switch_statement callees task.result task.checked.fuel task.depth task.checkedInput
      selector labels items task.checked.facts task.checked.accepted
  let child : ValidatorExpressionTask callees selector :=
    ⟨task.environment, task.checkedInput, ⟨fuel, facts, accepted⟩,
      fun id => by simp [lookup, task.bindings], task.initialized⟩
  exact .running _ child.output checked (.expression callees selector context child _ models)
    (.frame (.switchSelect state.functionId callees selector labels items context task result
      child.checked fuelEq) tail)

theorem validator_switch_value_transfer (program : Program) (entryType : IntType)
    (checked : CheckedSourceProgram program) (state : State) (callees : List Function)
    (selector : Expr) (labels : List SwitchLabel) (items : List BlockItem)
    (context : ValidatorFunctionContext program state.functionId callees)
    (task : ValidatorStatementTask callees (.switch selector labels items))
    (result : task.result = context.function.returnType)
    (checkedSelector : CheckedExpression callees task.checkedInput selector)
    (fuelEq : task.checked.fuel = checkedSelector.fuel + 1) (value : Value)
    (delivered : (ValidatorProtocol.value
      (task.environment.afterExpression checkedSelector.facts) selector.type).Models
        (.value value) state.locals)
    (tail : ValidatorContinuation program entryType state.functionId task.output state.continuation) :
    ValidatorMachineInvariant program entryType
      (resumeValue state (.switchSelect labels items) value) := by
  obtain ⟨_, models⟩ := delivered
  obtain ⟨fuel, c, fuelEq', selectorAccepted, arms, resultFacts⟩ :=
    checked_switch_statement callees task.result task.checked.fuel task.depth task.checkedInput
      selector labels items task.checked.facts task.checked.accepted
  have sameFuel : fuel = checkedSelector.fuel := by omega
  subst fuel
  have sameFacts : c = checkedSelector.facts :=
    Except.ok.inj (selectorAccepted.symm.trans checkedSelector.accepted)
  subst c
  let position := switchStart labels (value.cast value.type.promoted) items.length
  obtain ⟨armFacts, armAccepted⟩ := arms position (switch_start_mem labels _ _)
  let environment := task.environment.afterExpression checkedSelector.facts
  let arm := ValidatorStatementTask.ofChecked callees (.compound (items.drop position)) environment
    {task.checkedInput with initialized := checkedSelector.facts.initialized} task.bindings
    (fun id member => mem_validator_union id _ _ |>.mpr (Or.inr member))
    task.result (Jumps.switch task.depth) ⟨checkedSelector.fuel, armFacts, armAccepted⟩
  have armBindings : armFacts.state.bindings = task.checkedInput.bindings := by
    simpa using checked_statement_bindings callees task.result _ _ _ _ armFacts armAccepted
  have taskBindings : task.checked.facts.state.bindings = task.checkedInput.bindings :=
    checked_statement_bindings callees task.result _ _ _ _ task.checked.facts task.checked.accepted
  have taskInitialized : task.checked.facts.state.initialized = checkedSelector.facts.initialized := by
    rw [resultFacts]
  have normalEntails : arm.outputEnvironment.Entails task.outputEnvironment := by
    refine ⟨?_, ?_, ?_, ?_⟩
    · intro id
      simp only [lookup, arm, ValidatorStatementTask.ofChecked, armBindings, task.outputBindings,
        taskBindings]
    · exact arm.outputLayout.trans task.outputLayout.symm
    · intro id member
      rw [task.outputInitialized, taskInitialized] at member
      rw [arm.outputInitialized]
      obtain old | fresh := mem_validator_union id _ _ |>.mp member
      · exact mem_validator_union id _ _ |>.mpr
          (Or.inl (mem_validator_union id _ _ |>.mpr (Or.inl old)))
      · exact mem_validator_union id _ _ |>.mpr
          (Or.inl (mem_validator_union id _ _ |>.mpr (Or.inr fresh)))
    · intro id member
      simpa [arm.outputFresh, task.outputFresh, arm, ValidatorStatementTask.ofChecked,
        environment, ValidatorEnvironment.afterExpression] using member
  have certificate : ValidatorSwitchProtocol
      ⟨arm.environment, arm.outputEnvironment, arm.checked.facts.fallsThrough, arm.depth,
        arm.result.type, true, true⟩
      ⟨task.environment, task.outputEnvironment, task.checked.facts.fallsThrough, task.depth,
        task.result.type, true, true⟩ := {
    inputRestores := rfl
    outputRestores := rfl
    fallsOut := by rw [resultFacts]
    normal := fun _ => normalEntails
    breakExit := task.afterExpression_entails_output checkedSelector.facts (by
      intro id member
      rw [taskInitialized] at member
      exact Or.inr member)
    before := task.environment.afterExpression_entails checkedSelector.facts
    abrupt := fun allowed => allowed
    depth := rfl
    result := rfl }
  show ValidatorMachineInvariant program entryType
    {state with
      control := .statement (.compound (items.drop position))
      continuation := .switchEnd :: state.continuation}
  have outputShape : task.output = .flow ⟨task.environment, task.outputEnvironment,
      task.checked.facts.fallsThrough, task.depth, task.result.type, true, true⟩ := rfl
  rw [outputShape] at tail
  exact .running _ arm.output checked
    (.statement callees (.compound (items.drop position)) context arm result _ models)
    (.frame (.switchEnd state.functionId _ _ certificate) tail)

theorem validator_switch_end_transfer (program : Program) (entryType : IntType)
    (checkedProgram : CheckedSourceProgram program) (state : State)
    (input output : ValidatorFlowProtocol) (certificate : ValidatorSwitchProtocol input output)
    (flow : Flow) (delivered : input.Models flow state.locals)
    (tail : ValidatorContinuation program entryType state.functionId (.flow output)
      state.continuation) :
    ValidatorMachineInvariant program entryType (resumeFlow state .switchEnd flow) := by
  simp only [resumeFlow]
  cases flow with
  | normal =>
    change input.fallsThrough = true ∧ input.normal.Models state.locals at delivered
    exact .running _ (.flow output) checkedProgram
      (.delivered _ _ _ ⟨certificate.fallsOut,
        delivered.2.weaken _ _ (certificate.normal delivered.1)⟩) tail
  | «break» =>
    change input.allowsAbrupt = true ∧ input.loopDepth > 0 ∧
      (if input.restoresLayout then input.before.Models state.locals
        else input.before.Grown state.locals) at delivered
    simp only [certificate.inputRestores, ↓reduceIte] at delivered
    exact .running _ (.flow output) checkedProgram
      (.delivered _ _ _ ⟨certificate.fallsOut,
        delivered.2.2.weaken _ _ certificate.breakExit⟩) tail
  | «continue» =>
    change input.allowsAbrupt = true ∧ input.loopDepth > 1 ∧
      (if input.restoresLayout then input.before.Models state.locals
        else input.before.Grown state.locals) at delivered
    simp only [certificate.inputRestores, ↓reduceIte] at delivered
    have depth : output.loopDepth > 1 := by
      have inside := delivered.2.1
      rw [certificate.depth] at inside
      unfold Jumps.switch at inside
      split at inside <;> omega
    refine .running _ (.flow output) checkedProgram (.delivered _ _ _ ?_) tail
    simpa [Flow.leaveSwitch, ValidatorProtocol.Models, ValidatorFlowProtocol.Models,
      certificate.outputRestores]
      using And.intro (certificate.abrupt delivered.1)
        (And.intro depth (delivered.2.2.weaken _ _ certificate.before))
  | returned value =>
    change input.allowsAbrupt = true ∧ value.type = input.resultType ∧
      (if input.restoresLayout then input.before.Models state.locals
        else input.before.Grown state.locals) at delivered
    simp only [certificate.inputRestores, ↓reduceIte] at delivered
    refine .running _ (.flow output) checkedProgram (.delivered _ _ _ ?_) tail
    simpa [Flow.leaveSwitch, ValidatorProtocol.Models, ValidatorFlowProtocol.Models,
      certificate.outputRestores]
      using And.intro (certificate.abrupt delivered.1)
        (And.intro (delivered.2.1.trans certificate.result)
          (delivered.2.2.weaken _ _ certificate.before))

end EvoIR.Core.Source

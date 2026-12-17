import {
	createForm,
	dirtyFeature,
	type TDirtyFeature,
	type TForm,
	type TFormValidator
} from 'feature-form';
import { createState } from 'feature-state';
import * as z from 'zod';
import { type specta } from '@/environment';
import { isTimeOfDayMs, isWeekdayMask, timeOnlyFromMs, type TWeekday } from '@/lib';
import { getCatalogItemKey, type TCatalogItem } from '@/modules/catalog';

export class BlockIntentionFormCx {
	public readonly mode: TBlockIntentionFormMode;
	public readonly $form: TForm<TBlockIntentionFormData, [TDirtyFeature<TBlockIntentionFormData>]>;
	// Note: Incremented after resets so React field UIs can remount local state
	public readonly $resetRevision = createState(0);

	constructor(options: TBlockIntentionFormCxOptions = {}) {
		const { mode = 'create', initialData = createDefaultBlockIntentionFormData() } = options;
		this.mode = mode;
		this.$form = createForm<TBlockIntentionFormData>({
			fields: {
				name: {
					defaultValue: initialData.name,
					validator: z
						.string()
						.trim()
						.min(1, 'Enter a name')
						.max(
							blockIntentionFormConfig.name.maxLength,
							`Use ${blockIntentionFormConfig.name.maxLength} characters or less`
						)
				},
				scope: {
					defaultValue: initialData.scope,
					validator: z.enum(['blockTargets', 'allowTargets', 'wholeDevice'])
				},
				baseTargets: {
					defaultValue: [...initialData.baseTargets],
					validator: z.array(z.custom<TCatalogItem>())
				},
				exceptionTargets: {
					defaultValue: [...initialData.exceptionTargets],
					validator: z.array(z.custom<TCatalogItem>())
				},
				enforcementMode: {
					defaultValue: initialData.enforcementMode,
					validator: z.enum(['casual', 'balanced', 'strict'])
				},
				balancedDelayMs: {
					defaultValue: initialData.balancedDelayMs,
					validator: z
						.number()
						.int()
						.min(
							blockIntentionFormConfig.balancedDelay.minMs,
							`Choose at least ${formatBalancedDelayMs(
								blockIntentionFormConfig.balancedDelay.minMs
							)}`
						)
						.max(
							blockIntentionFormConfig.balancedDelay.maxMs,
							`Choose ${formatBalancedDelayMs(
								blockIntentionFormConfig.balancedDelay.maxMs
							)} or less`
						)
				},
				schedules: {
					defaultValue: initialData.schedules.map((schedule) => ({ ...schedule })),
					validator: createSchedulesValidator()
				}
			},
			validator: blockIntentionFormValidator,
			validateOn: ['submit'],
			revalidateOn: ['submit', 'blur', 'change']
		}).with(dirtyFeature<TBlockIntentionFormData>());
	}

	public static fromIntention(
		intention: specta.Intention,
		options: Omit<TBlockIntentionFormCxOptions, 'initialData' | 'mode'> = {}
	): BlockIntentionFormCx | null {
		const initialData = getFormDataFromIntention(intention);
		if (initialData == null) {
			return null;
		}

		return new BlockIntentionFormCx({
			mode: 'edit',
			initialData,
			...options
		});
	}

	public resetToIntention(intention: specta.Intention): void {
		const formData = getFormDataFromIntention(intention);
		if (formData == null) {
			throw new Error('BlockIntentionFormCx can only reset from a block intention');
		}

		this.$form.fields.name.defaultValue = formData.name;
		this.$form.fields.scope.defaultValue = formData.scope;
		this.$form.fields.baseTargets.defaultValue = [...formData.baseTargets];
		this.$form.fields.exceptionTargets.defaultValue = [...formData.exceptionTargets];
		this.$form.fields.enforcementMode.defaultValue = formData.enforcementMode;
		this.$form.fields.balancedDelayMs.defaultValue = formData.balancedDelayMs;
		this.$form.fields.schedules.defaultValue = formData.schedules.map((schedule) => ({
			...schedule
		}));

		this.$form.reset();
		this.$form.resetDirty();
		this.$resetRevision.set((revision) => revision + 1);
	}

	public updateSchedule(index: number, update: Partial<TBlockScheduleFormData>): void {
		const schedules = this.$form.fields.schedules.get() ?? [];
		const current = schedules[index];
		if (current == null) {
			return;
		}

		this.$form.fields.schedules.set(
			schedules.map((schedule, scheduleIndex) => {
				return scheduleIndex === index ? { ...schedule, ...update } : schedule;
			})
		);
	}

	public addSchedule(): void {
		const schedules = this.$form.fields.schedules.get() ?? [];
		this.$form.fields.schedules.set([...schedules, createDefaultBlockSchedule()]);
	}

	public removeSchedule(index: number): void {
		const schedules = this.$form.fields.schedules.get() ?? [];
		if (schedules.length <= 1) {
			return;
		}

		this.$form.fields.schedules.set(
			schedules.filter((_, scheduleIndex) => scheduleIndex !== index)
		);
	}

	public getValidCreateIntentionParams(): specta.CreateIntentionParams | null {
		const formData = this.$form.getValidData();
		if (formData == null) {
			return null;
		}

		const targetActions = getTargetActionsForScope(formData.scope);
		return {
			name: formData.name.trim(),
			behavior: {
				type: 'block',
				scope: formData.scope,
				enforcementMode: formData.enforcementMode,
				balancedDelayMs: formData.balancedDelayMs,
				targets:
					targetActions != null
						? [
								...formData.baseTargets.map((item) =>
									getWritableTargetParam(item, targetActions.base)
								),
								...formData.exceptionTargets
									.filter((item) => item.type === 'website')
									.map((item) => getWritableTargetParam(item, targetActions.exception))
							]
						: []
			},
			conditions: formData.schedules.flatMap((schedule): specta.WriteIntentionConditionParams[] => {
				return [
					{
						transition: 'start',
						rule: {
							type: 'schedule',
							timeOfDayMs: schedule.startTimeOfDayMs,
							weekdaysMask: schedule.weekdaysMask
						}
					},
					{
						transition: 'end',
						rule: {
							type: 'schedule',
							timeOfDayMs: schedule.endTimeOfDayMs,
							weekdaysMask: schedule.weekdaysMask
						}
					}
				];
			})
		};
	}

	public getValidUpdateIntentionParams(intentionId: number): specta.UpdateIntentionParams | null {
		const params = this.getValidCreateIntentionParams();
		if (params == null) {
			return null;
		}

		return {
			intentionId,
			...params
		};
	}
}

interface TBlockIntentionFormCxOptions {
	mode?: TBlockIntentionFormMode;
	initialData?: TBlockIntentionFormData;
}

export type TBlockIntentionFormMode = 'create' | 'edit';

export interface TBlockIntentionFormData {
	name: string;
	scope: specta.IntentionBlockScope;
	baseTargets: TCatalogItem[];
	exceptionTargets: TCatalogItem[];
	enforcementMode: specta.IntentionEnforcementMode;
	balancedDelayMs: number;
	schedules: TBlockScheduleFormData[];
}

export interface TBlockScheduleFormData {
	id: string;
	startTimeOfDayMs: specta.TimeOnly;
	endTimeOfDayMs: specta.TimeOnly;
	weekdaysMask: specta.WeekdayMask | null;
}

export function getFormDataFromIntention(
	intention: specta.Intention
): TBlockIntentionFormData | null {
	if (intention.behavior.type !== 'block') {
		return null;
	}

	const block = intention.behavior;
	const targetActions = getTargetActionsForScope(block.scope);
	return {
		name: intention.name,
		scope: block.scope,
		baseTargets: targetActions == null ? [] : getCatalogItemsForAction(block, targetActions.base),
		exceptionTargets:
			targetActions == null ? [] : getCatalogItemsForAction(block, targetActions.exception),
		enforcementMode: block.enforcementMode,
		balancedDelayMs: block.balancedDelayMs,
		schedules: getSchedulesFromIntention(intention)
	};
}

function getSchedulesFromIntention(intention: specta.Intention): TBlockScheduleFormData[] {
	const starts = intention.conditions.filter(
		(condition) => condition.transition === 'start' && condition.rule.type === 'schedule'
	);
	const ends = intention.conditions.filter(
		(condition) => condition.transition === 'end' && condition.rule.type === 'schedule'
	);
	if (starts.length === 0) {
		return [createDefaultBlockSchedule()];
	}

	return starts.flatMap((start, index) => {
		if (start.rule.type !== 'schedule') {
			return [];
		}

		const end = ends[index];
		return [
			{
				id: crypto.randomUUID(),
				startTimeOfDayMs: start.rule.timeOfDayMs,
				endTimeOfDayMs:
					end?.rule.type === 'schedule'
						? end.rule.timeOfDayMs
						: defaultEndTime(start.rule.timeOfDayMs),
				weekdaysMask: start.rule.weekdaysMask
			}
		];
	});
}

function defaultEndTime(startTimeOfDayMs: specta.TimeOnly): specta.TimeOnly {
	return timeOnlyFromMs(Math.min(startTimeOfDayMs + 60 * 60_000, 24 * 60 * 60_000 - 60_000));
}

function getCatalogItemsForAction(
	block: Extract<specta.IntentionBehavior, { type: 'block' }>,
	action: specta.IntentionBlockTargetAction
): TCatalogItem[] {
	return [
		...block.appTargets
			.filter((target) => target.action === action)
			.map((target): TCatalogItem => ({
				type: 'app',
				stableId: target.app.stableId,
				name: target.app.name,
				bundleId: target.app.bundleId,
				processPath: target.app.processPath,
				icon: target.app.icon,
				color: target.app.color
			})),
		...block.websiteTargets
			.filter((target) => target.action === action)
			.map((target): TCatalogItem => ({
				type: 'website',
				hostname: target.website.hostname,
				path: target.path,
				name: target.website.name,
				icon: target.website.icon,
				color: target.website.color
			}))
	];
}

function getWritableTargetParam(
	item: TCatalogItem,
	action: specta.IntentionBlockTargetAction
): specta.WriteIntentionBlockTargetParams {
	switch (item.type) {
		case 'app':
			return {
				type: 'app',
				action,
				stableId: item.stableId,
				name: item.name,
				bundleId: item.bundleId,
				processPath: item.processPath,
				icon: item.icon,
				color: item.color
			};
		case 'website':
			return {
				type: 'website',
				action,
				hostname: item.hostname,
				path: item.path,
				name: item.name,
				icon: item.icon,
				color: item.color
			};
	}
}

function getTargetActionsForScope(scope: specta.IntentionBlockScope): TBlockTargetActions | null {
	switch (scope) {
		case 'blockTargets':
			return { base: 'block', exception: 'allow' };
		case 'allowTargets':
			return { base: 'allow', exception: 'block' };
		case 'wholeDevice':
			return null;
	}
}

interface TBlockTargetActions {
	base: specta.IntentionBlockTargetAction;
	exception: specta.IntentionBlockTargetAction;
}

export function createDefaultBlockIntentionFormData(): TBlockIntentionFormData {
	return {
		name: '',
		scope: 'blockTargets',
		baseTargets: [],
		exceptionTargets: [],
		enforcementMode: 'balanced',
		balancedDelayMs: blockIntentionFormConfig.balancedDelay.defaultMs,
		schedules: [createDefaultBlockSchedule()]
	};
}

export function createDefaultBlockSchedule(): TBlockScheduleFormData {
	return {
		id: crypto.randomUUID(),
		startTimeOfDayMs: timeOnlyFromMs(9 * 60 * 60 * 1_000),
		endTimeOfDayMs: timeOnlyFromMs(17 * 60 * 60 * 1_000),
		weekdaysMask: null
	};
}

// MARK: - Validation

function createSchedulesValidator() {
	const timeOfDay = z.custom<specta.TimeOnly>(
		(value) => typeof value === 'number' && isTimeOfDayMs(value),
		'Enter a valid time'
	);

	return z
		.array(
			z.object({
				id: z.string().min(1),
				startTimeOfDayMs: timeOfDay,
				endTimeOfDayMs: timeOfDay,
				weekdaysMask: z
					.custom<specta.WeekdayMask>(
						(value) => typeof value === 'number' && isWeekdayMask(value),
						'Choose at least one day'
					)
					.nullable()
			})
		)
		.min(1, 'Add a block')
		.superRefine((schedules, ctx) => {
			schedules.forEach((schedule, index) => {
				if (schedule.endTimeOfDayMs <= schedule.startTimeOfDayMs) {
					ctx.addIssue({
						code: 'custom',
						path: [index, 'endTimeOfDayMs'],
						message: 'Choose an end time after the start time'
					});
				}
			});
		});
}

const blockIntentionFormValidator = {
	'~standard': {
		version: 1,
		vendor: 'abstand',
		validate(value) {
			const formData = value as TBlockIntentionFormData;
			if (formData.scope === 'wholeDevice') {
				return { value: formData };
			}
			if (formData.baseTargets.length === 0) {
				return {
					issues: [
						{
							path: ['baseTargets'],
							message: 'Choose at least one app or website'
						}
					]
				};
			}

			const duplicateException = formData.exceptionTargets
				.filter((item) => item.type === 'website')
				.find((exceptionTarget) => {
					const itemKey = getCatalogItemKey(exceptionTarget);
					return formData.baseTargets.some(
						(baseTarget) => getCatalogItemKey(baseTarget) === itemKey
					);
				});
			if (duplicateException != null) {
				return {
					issues: [
						{
							path: ['exceptionTargets'],
							message: 'Remove targets that appear in both lists'
						}
					]
				};
			}

			return { value: formData };
		}
	}
} satisfies TFormValidator<TBlockIntentionFormData>;

// MARK: - Config

export const blockIntentionFormConfig = {
	name: {
		maxLength: 80
	},
	balancedDelay: {
		defaultMs: 15_000,
		minMs: 5_000,
		maxMs: 120_000,
		stepMs: 5_000
	},
	weekdayOptions: [
		{ value: 'mon', shortLabel: 'M', label: 'Monday' },
		{ value: 'tue', shortLabel: 'T', label: 'Tuesday' },
		{ value: 'wed', shortLabel: 'W', label: 'Wednesday' },
		{ value: 'thu', shortLabel: 'T', label: 'Thursday' },
		{ value: 'fri', shortLabel: 'F', label: 'Friday' },
		{ value: 'sat', shortLabel: 'S', label: 'Saturday' },
		{ value: 'sun', shortLabel: 'S', label: 'Sunday' }
	] satisfies TWeekdayOption[]
} as const;

interface TWeekdayOption {
	value: TWeekday;
	shortLabel: string;
	label: string;
}

function formatBalancedDelayMs(delayMs: number): string {
	const seconds = delayMs / 1_000;
	return `${seconds} ${seconds === 1 ? 'second' : 'seconds'}`;
}

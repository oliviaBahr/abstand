import { type TValidationStatusValue } from 'feature-form';
import { useCompute } from 'feature-react/state';
import React from 'react';
import {
	Button,
	InputGroup,
	InputGroupInput,
	InputGroupStepper,
	PlusIcon,
	ToggleGroup,
	ToggleGroupItem,
	Tooltip,
	XIcon
} from '@/components';
import { specta } from '@/environment';
import {
	addTimeOfDayMs,
	formatTimeInput,
	isWeekday,
	parseTimeInput,
	weekdayMaskFromWeekdays,
	weekdaysFromWeekdayMask
} from '@/lib';
import { SettingsGroup, SettingsRow } from '@/modules/settings';
import {
	blockIntentionFormConfig,
	type BlockIntentionFormCx,
	type TBlockScheduleFormData
} from '../../BlockIntentionFormCx';

export const WhenSection: React.FC<TWhenSectionProps> = (props) => {
	const { formCx, isDisabled = false } = props;
	const schedules = useCompute(formCx.$form.fields.schedules, (value) => value ?? [], [formCx]);
	const schedulesStatus = useCompute(formCx.$form.fields.schedules.status, (status) => status, [
		formCx
	]);

	return (
		<div className="space-y-2.5">
			{schedules.map((schedule, index) => (
				<ScheduleBlock
					key={schedule.id}
					formCx={formCx}
					schedule={schedule}
					index={index}
					canRemove={schedules.length > 1}
					errors={getScheduleErrors(schedulesStatus, index)}
					isDisabled={isDisabled}
				/>
			))}
			<Button
				type="button"
				variant="soft"
				disabled={isDisabled}
				onClick={() => formCx.addSchedule()}
			>
				<PlusIcon />
				Add block
			</Button>
		</div>
	);
};

interface TWhenSectionProps {
	formCx: BlockIntentionFormCx;
	isDisabled?: boolean;
}

const ScheduleBlock: React.FC<TScheduleBlockProps> = (props) => {
	const { formCx, schedule, index, canRemove, errors, isDisabled = false } = props;
	const timeError = errors.endTimeOfDayMs ?? errors.startTimeOfDayMs;

	return (
		<SettingsGroup title={index === 0 ? 'When' : undefined}>
			<SettingsRow
				label="Time"
				description={timeError}
				descriptionVariant={timeError != null ? 'error' : 'default'}
				variant="compact"
				contentClassName="min-w-0 shrink flex-wrap justify-end"
			>
				<TimeInput
					value={schedule.startTimeOfDayMs}
					onValueChange={(startTimeOfDayMs) => formCx.updateSchedule(index, { startTimeOfDayMs })}
					ariaLabel="Start time"
					isInvalid={errors.startTimeOfDayMs != null}
					isDisabled={isDisabled}
				/>
				<span className="text-base-500 text-sm">to</span>
				<TimeInput
					value={schedule.endTimeOfDayMs}
					onValueChange={(endTimeOfDayMs) => formCx.updateSchedule(index, { endTimeOfDayMs })}
					ariaLabel="End time"
					isInvalid={errors.endTimeOfDayMs != null}
					isDisabled={isDisabled}
				/>
			</SettingsRow>
			<SettingsRow
				label="Days"
				description={errors.weekdaysMask}
				descriptionVariant={errors.weekdaysMask != null ? 'error' : 'default'}
				variant="compact"
				contentClassName="min-w-0 shrink flex-wrap justify-end"
			>
				<WeekdayToggles
					weekdaysMask={schedule.weekdaysMask}
					isDisabled={isDisabled}
					onWeekdaysMaskChange={(weekdaysMask) => formCx.updateSchedule(index, { weekdaysMask })}
				/>
				{canRemove && (
					<Button
						type="button"
						variant="ghost"
						size="icon-sm"
						aria-label="Remove block"
						disabled={isDisabled}
						onClick={() => formCx.removeSchedule(index)}
					>
						<XIcon />
					</Button>
				)}
			</SettingsRow>
		</SettingsGroup>
	);
};

interface TScheduleBlockProps {
	formCx: BlockIntentionFormCx;
	schedule: TBlockScheduleFormData;
	index: number;
	canRemove: boolean;
	errors: TScheduleErrors;
	isDisabled?: boolean;
}

const WeekdayToggles: React.FC<TWeekdayTogglesProps> = (props) => {
	const { weekdaysMask, onWeekdaysMaskChange, isDisabled = false } = props;
	const selectedWeekdays = React.useMemo(() => {
		if (weekdaysMask == null) {
			return blockIntentionFormConfig.weekdayOptions.map((weekday) => weekday.value);
		}

		return weekdaysFromWeekdayMask(weekdaysMask);
	}, [weekdaysMask]);

	const handleWeekdaysChange = React.useCallback(
		(values: string[]) => {
			const weekdays = values.filter(isWeekday);
			if (weekdays.length === 0) {
				return;
			}

			const everyDay = weekdays.length === blockIntentionFormConfig.weekdayOptions.length;
			onWeekdaysMaskChange(everyDay ? null : weekdayMaskFromWeekdays(weekdays));
		},
		[onWeekdaysMaskChange]
	);

	return (
		<ToggleGroup
			multiple
			variant="outline"
			value={selectedWeekdays}
			onValueChange={handleWeekdaysChange}
		>
			{blockIntentionFormConfig.weekdayOptions.map((weekday) => (
				<Tooltip key={weekday.value} content={weekday.label}>
					<ToggleGroupItem value={weekday.value} disabled={isDisabled} aria-label={weekday.label}>
						<span className="text-sm">{weekday.shortLabel}</span>
					</ToggleGroupItem>
				</Tooltip>
			))}
		</ToggleGroup>
	);
};

interface TWeekdayTogglesProps {
	weekdaysMask: specta.WeekdayMask | null;
	onWeekdaysMaskChange: (weekdaysMask: specta.WeekdayMask | null) => void;
	isDisabled?: boolean;
}

const TimeInput: React.FC<TTimeInputProps> = (props) => {
	const { value, onValueChange, ariaLabel, isInvalid = false, isDisabled = false } = props;

	const handleChange = React.useCallback(
		(event: React.ChangeEvent<HTMLInputElement>) => {
			const timeOfDayMs = parseTimeInput(event.target.value);
			if (timeOfDayMs == null) {
				return;
			}

			onValueChange(timeOfDayMs);
		},
		[onValueChange]
	);

	return (
		<InputGroup className="w-25">
			<InputGroupInput
				type="time"
				step={stepMs / 1_000}
				value={formatTimeInput(value)}
				disabled={isDisabled}
				onChange={handleChange}
				aria-label={ariaLabel}
				aria-invalid={isInvalid}
			/>
			<InputGroupStepper
				onIncrement={() => onValueChange(addTimeOfDayMs(value, stepMs))}
				onDecrement={() => onValueChange(addTimeOfDayMs(value, -stepMs))}
				incrementDisabled={isDisabled}
				decrementDisabled={isDisabled}
				incrementLabel={`Increase ${ariaLabel}`}
				decrementLabel={`Decrease ${ariaLabel}`}
			/>
		</InputGroup>
	);
};

interface TTimeInputProps {
	value: specta.TimeOnly;
	onValueChange: (value: specta.TimeOnly) => void;
	ariaLabel: string;
	isInvalid?: boolean;
	isDisabled?: boolean;
}

type TScheduleErrors = Partial<Record<keyof TBlockScheduleFormData, string>>;

function getScheduleErrors(status: TValidationStatusValue, scheduleIndex: number): TScheduleErrors {
	const errors: TScheduleErrors = {};
	if (status.type !== 'invalid') {
		return errors;
	}

	for (const error of status.errors) {
		const [index, key] = error.path ?? [];
		if (index !== scheduleIndex || typeof key !== 'string') {
			continue;
		}

		if (key === 'startTimeOfDayMs' || key === 'endTimeOfDayMs' || key === 'weekdaysMask') {
			errors[key] ??= error.message;
		}
	}

	return errors;
}

const stepMs = 5 * 60 * 1_000;

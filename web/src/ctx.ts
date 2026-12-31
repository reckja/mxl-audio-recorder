import { createContext, useContext, type Dispatch, type MutableRefObject } from 'react';
import type { State } from './types';
import type { Action } from './store';

export interface AppCtx { state: State; dispatch: Dispatch<Action>; stateRef: MutableRefObject<State>; canUndo: boolean; canRedo: boolean }
export const Ctx = createContext<AppCtx>(null as unknown as AppCtx);
export const useApp = () => useContext(Ctx);
